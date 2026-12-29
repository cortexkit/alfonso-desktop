//! A hire proposal that the paired computer Shed filed, answered on its card
//! or changed first and hired from the form. Every read the card and the
//! form make, and every write, goes to Shed. This computer holds a project
//! and a workspace under the very same ids, with other names, folders,
//! models and personas: a read or a hire that went here instead would show
//! or send what Shed never offered, and the counts below would see it.
//!
//! An answer is counted as Prefrontal's `ask.persist_answer` (the app's
//! `Op::CoreAskAnswer`) and an edited hire as an `agent.hire` naming the
//! proposal. Each is one logical dispatch, and on a paired computer one
//! `link.change`: the recorder marks every change it is asked as a write.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use alfonso_core::wire::computers::{Device, Inventory};
use rune::accesskit::Action;
use rune::{Key, KeyEvent, Mods};
use subc_client_rs::CallError;

use super::*;
use crate::dialog::Dialog;
use crate::dialog::hire as form;
use crate::dialog::hire::scenes::sample;
use crate::dialog::one_holder::By;
use crate::panes::ask_dialog::proposal as card;
use crate::screen_tests::rect_of;

/// Shed's project and workspace, and the ids this computer's own decoys
/// share with them.
const PROJECT: &str = "remote-project";
const SPACE: &str = "remote-space";
/// The proposal's name and purpose.
const NAME: &str = "paired-triage";
const PURPOSE: &str = "Triage new GitHub issues for this project.";
/// Shed's two folders of the project, in the order Shed registered them,
/// and its workspace's folder.
const FIRST: &str = "/paired/first";
const SECOND: &str = "/paired/second";
const SPACE_ROOT: &str = "/paired/space";
/// The model the proposal names, which Shed offers on OpenCode.
const MODEL: &str = "claude-opus-4-7";
/// The only model Shed offers on Claude Code.
const CLAUDE_MODEL: &str = "claude-sonnet-paired";

/// The project and workspace this computer registers under Shed's ids, with
/// other names and folders.
const DECOY: &[u8] = br#"{"result":{
    "projects":[{"projectId":"remote-project","name":"Decoy project","roots":["/decoy"],
        "rootRecords":[{"root":"/decoy","approval":{"state":"approved"}}]}],
    "workspaces":[{"workspaceId":"remote-space","name":"Decoy workspace","root":"/decoy-space",
        "approval":{"state":"approved"}}]}}"#;

/// What this computer's own hire calls were, by operation and parameters.
type Local = Rc<RefCell<Vec<(Op, Value)>>>;

/// This computer's answers to the hire form's calls: its own personas and
/// models, none of which Shed offers. Every call is kept, so a test sees
/// that none came here.
fn decoy(local: &Local, op: Op, params: Value) -> Result<Vec<u8>, CallError> {
    local.borrow_mut().push((op, params.clone()));
    let reply = match op {
        Op::CoreAgentPersonaChoices => json!({"result": {"choices": [{
            "id": "decoy-head", "title": "Decoy head", "source": {"kind": "builtin"},
            "description": "", "selectable": true, "default": true,
        }]}}),
        Op::RoutingHeadChoices => json!({"result": {
            "catalog_version": "1", "runner_module": params["runner_module"],
            "models": [{"provider": "decoy", "model": "decoy-model", "service_tiers": ["standard"]}],
        }}),
        Op::CoreAgentConfiguration => json!({"result": {
            "persona": {"id": "decoy-head"}, "capabilities": [], "flows": [], "skills": [],
        }}),
        _ => {
            return Err(CallError::NotSent(
                std::io::Error::other("this computer holds no such answer").into(),
            ));
        }
    };
    Ok(bytes(&reply))
}

/// The proposal as Shed lists it: a hire into Shed's project, starting in
/// its second folder.
fn project_decision() -> Value {
    json!({
        "action": "hire", "name": NAME, "tag": NAME, "persona": "swe-head",
        "placement": {"hire": true, "project_id": PROJECT},
        "harness": "opencode2", "model": {"provider": "anthropic", "model": MODEL},
        "purpose": PURPOSE, "start_folder": SECOND,
    })
}

/// A proposal of a head for Shed's workspace.
fn workspace_decision() -> Value {
    json!({
        "action": "hire", "name": NAME, "tag": NAME, "persona": "swe-head",
        "placement": {"role": "workspace_head", "workspace_id": SPACE},
        "harness": "opencode2", "model": {"provider": "anthropic", "model": MODEL},
        "purpose": PURPOSE,
    })
}

/// Shed's project with `folders`, each a path and the state of its
/// approval there, in the order Shed registered them.
fn project_with(folders: &[(&str, &str)]) -> Value {
    let roots: Vec<&str> = folders.iter().map(|(path, _)| *path).collect();
    let records: Vec<Value> = folders
        .iter()
        .map(|(path, state)| json!({"root": path, "approval": {"state": state}}))
        .collect();
    json!({"projectId": PROJECT, "name": "Paired project", "roots": roots, "rootRecords": records})
}

/// Shed's project with both its folders approved.
fn approved_project() -> Value {
    project_with(&[(FIRST, "approved"), (SECOND, "approved")])
}

/// Shed's answer to `enumerate`: `project`, and its workspace with an
/// approved folder.
fn enumerated(project: Value) -> Vec<u8> {
    bytes(&json!({"result": {
        "projects": [project],
        "workspaces": [{
            "workspaceId": SPACE, "name": "Paired workspace", "root": SPACE_ROOT,
            "approval": {"state": "approved"},
        }],
    }}))
}

/// Routing's list on Shed of the models a harness runs.
fn models(runner: &str, models: &[&str]) -> Vec<u8> {
    let models: Vec<Value> = models
        .iter()
        .map(
            |model| json!({"provider": "anthropic", "model": model, "service_tiers": ["standard"]}),
        )
        .collect();
    bytes(&json!({"result": {
        "catalog_version": "1", "runner_module": runner, "models": models,
    }}))
}

/// Makes Shed answer the card's and the form's reads, the hire, and the
/// outcome read, with `listing` as its projects and workspaces.
fn answers_as_shed(shed: &Recorder, listing: Vec<u8>) {
    let choices = json!({"result": {"choices": [
        {"id": "swe-head", "title": "Paired SWE head", "source": {"kind": "builtin"},
            "description": "", "selectable": true, "default": true},
        {"id": "paired-tester", "title": "Paired tester", "source": {"kind": "builtin"},
            "description": "", "selectable": true},
    ]}});
    let preview = json!({"result": {
        "persona": {"id": "swe-head"}, "capabilities": [], "flows": [], "skills": [],
    }});
    shed.reply("enumerate", listing)
        .reply("agent.persona_choices", bytes(&choices))
        .reply_when(
            "route.head_choices",
            json!({"harness": "opencode2"}),
            models("thalamus-harness", &[MODEL]),
        )
        .reply_when(
            "route.head_choices",
            json!({"harness": "claude-code"}),
            models("thalamus-harness", &[CLAUDE_MODEL]),
        )
        .reply_when(
            "agent.configuration",
            json!({"personaId": "swe-head"}),
            bytes(&preview),
        )
        .reply(
            "agent.hire",
            bytes(&sample("hire-change-first-paired-desktop")["reply"]),
        )
        .reply(
            "ask.get",
            bytes(&sample("ask-answered-hire-started")["reply"]),
        );
}

/// The computer list, naming Shed and Workshop.
fn named() -> Inventory {
    let device = |fingerprint: &str, name: &str| Device {
        fingerprint: fingerprint.into(),
        name: Some(name.into()),
        platform: None,
        class: "computer".into(),
        trust: None,
        tunnel: "established".into(),
        carrier: None,
        last_seen: None,
        shares: None,
        remote_pairing: None,
        vault_held: None,
        pairing_release_build: None,
        proof: None,
        hub_conflict: None,
        ..Device::default()
    };
    Inventory {
        fingerprint: None,
        name: None,
        unpaired_hub: None,
        local_network_refused: false,
        devices: vec![device(SHED, "Shed"), device(WORKSHOP, "Workshop")],
        ..Inventory::default()
    }
}

/// The reads and writes of a proposal's card and its form, by method.
fn proposal_methods() -> [&'static str; 8] {
    [
        Op::CoreChatHosts.name(),
        Op::ProjectsEnumerate.name(),
        Op::CoreAgentPersonaChoices.name(),
        Op::RoutingHeadChoices.name(),
        Op::CoreAgentConfiguration.name(),
        Op::CoreAgentHire.name(),
        Op::CoreAskAnswer.name(),
        Op::CoreAskGet.name(),
    ]
}

/// How many of each read of the card and the form a computer was asked.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Reads {
    folders: usize,
    personas: usize,
    models: usize,
    previews: usize,
}

fn reads(on: &Recorder) -> Reads {
    Reads {
        folders: count(on, Op::ProjectsEnumerate),
        personas: count(on, Op::CoreAgentPersonaChoices),
        models: count(on, Op::RoutingHeadChoices),
        previews: count(on, Op::CoreAgentConfiguration),
    }
}

/// How many times a computer was asked `op`.
fn count(on: &Recorder, op: Op) -> usize {
    on.asked()
        .iter()
        .filter(|asked| asked.method == op.name())
        .count()
}

/// Every change a computer was asked to make, each one `link.change`, by
/// method.
fn changes(on: &Recorder) -> Vec<String> {
    on.asked()
        .into_iter()
        .filter(|asked| asked.write)
        .map(|asked| asked.method)
        .collect()
}

/// The parameters of every write of `op` a computer was asked.
fn sent(on: &Recorder, op: Op) -> Vec<Value> {
    on.asked()
        .into_iter()
        .filter(|asked| asked.write && asked.method == op.name())
        .map(|asked| asked.params)
        .collect()
}

/// Compare the fixed fields separately from the generated request key
/// and the optional avatar.
fn without_drawn(params: &Value) -> Value {
    let mut params = params.clone();
    let members = params.as_object_mut().expect("the hire's parameters");
    let key = members.remove("request_key");
    assert!(
        key.as_ref()
            .and_then(Value::as_str)
            .is_some_and(|key| !key.trim().is_empty()),
        "the hire's request key: {key:?}"
    );
    if let Some(avatar) = members.remove("avatar") {
        assert!(avatar.is_object(), "{avatar}");
    }
    params
}

/// The hire Change first sends on the project proposal `id`, unchanged but
/// for its folder.
fn project_hire(id: &str, folder: &str) -> Value {
    json!({
        "name": NAME, "tag": NAME, "persona": "swe-head",
        "placement": {"hire": true, "project_id": PROJECT},
        "harness": "opencode2", "model": {"provider": "anthropic", "model": MODEL},
        "purpose": PURPOSE, "start_folder": folder, "proposal": id,
    })
}

/// Whether the control `key` is drawn and can be pressed.
fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| !element.exiting && element.key.as_deref() == Some(key) && element.focusable)
}

/// The open menu's rows by their spoken labels, top to bottom.
fn menu_rows(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting && element.role.starts_with("menuitem"))
        .filter_map(|element| element.label)
        .collect()
}

/// A press on the open menu's row `label`.
fn pick(w: &mut Paired, label: &str) {
    let row =
        w.rt.elements()
            .into_iter()
            .find(|element| {
                !element.exiting
                    && element.role.starts_with("menuitem")
                    && element.label.as_deref() == Some(label)
            })
            .unwrap_or_else(|| panic!("no menu row {label:?}; rows {:?}", menu_rows(&w.rt)));
    crate::screen_tests::click(&mut w.rt, row.rect);
    w.idle();
}

/// The hire form the window shows, when it shows one.
fn changed_form(rt: &Runtime<App>) -> Option<&form::Opened> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Hire(opened)) => Some(opened),
        _ => None,
    }
}

/// A window whose focused Alfonso is on Workshop, with Shed listing its
/// proposal; this computer holds the decoys.
struct Filed {
    w: Paired,
    shed: Arc<Recorder>,
    workshop: Arc<Recorder>,
    local: Local,
    id: String,
    /// How many calls this computer and Workshop had been asked before the
    /// proposal was listed: the window's own reads, not the proposal's.
    here_from: usize,
    workshop_from: usize,
}

/// Shed lists a proposal of `decision` and answers `enumerate` with
/// `listing`.
fn filed(decision: Value, listing: Vec<u8>) -> Filed {
    let mut list = sample("ask-list-open-proposals")["reply"].clone();
    let mut row = list["result"][0].take();
    row["askerAgentID"] = json!(focus_agent());
    row["hireDecision"] = decision;
    list["result"] = json!([row]);
    let id = ids(&list)[0].clone();
    let (mut w, workshop, shed) = with_shed(&json!({"result": []}), &list, hiring_computer());
    answers_as_shed(&shed, listing);
    let local = Local::default();
    let calls = local.clone();
    w.rt.update(move |s, _| {
        s.data.computers.inventory = Some(named());
        s.data.projects.registry =
            Some(alfonso_core::wire::projects::listing(DECOY).expect("the decoy registry"));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| decoy(&calls, op, params)));
    });
    let listed = id.clone();
    w.until("Shed's proposal", move |rt| {
        rt.state
            .model
            .asks
            .iter()
            .any(|ask| ask.id == listed && ask.hire.is_some())
    });
    assert_eq!(w.rt.state.data.asks.computer_of(&id), Some(Some(SHED)));
    let (here_from, workshop_from) = (w.here.asked().len(), workshop.asked().len());
    Filed {
        w,
        shed,
        workshop,
        local,
        id,
        here_from,
        workshop_from,
    }
}

impl Filed {
    /// Opens the proposal's card, as a press on its row would, and waits
    /// for Shed to answer the card's reads.
    fn open_card(&mut self) {
        let id = self.id.clone();
        self.w.rt.update(move |s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            assert!(crate::panes::ask_dialog::open(
                s,
                By::Itself(s.windows.first_id()),
                &id
            ));
        });
        let shed = self.shed.clone();
        self.w
            .until("the card's reads answered by Shed", move |rt| {
                rect_of(rt, card::DECLINE).is_some()
                    && shed.answered(Op::ProjectsEnumerate.name()) >= 1
                    && shed.answered(Op::CoreAgentPersonaChoices.name()) >= 1
            });
        self.w.idle();
    }

    /// Change first, by pointer, and waits until the form can hire.
    fn change_first(&mut self) {
        approvals::hit(&mut self.w, card::CHANGE, 0.);
        self.w.until("the changed form, able to hire", |rt| {
            enabled(rt, form::HIRE)
        });
        self.w.idle();
    }

    /// Hire on the form, by pointer, and waits for Shed to be asked.
    fn hire(&mut self) {
        approvals::hit(&mut self.w, form::HIRE, 0.);
        let shed = self.shed.clone();
        self.w.until("the hire at Shed", move |_| {
            !sent(&shed, Op::CoreAgentHire).is_empty()
        });
        self.w.idle();
    }

    /// Checks that neither this computer nor Workshop was asked anything of
    /// the proposal since it was listed, and nothing was written there.
    fn nothing_elsewhere(&self) {
        let local: Vec<&str> = self
            .local
            .borrow()
            .iter()
            .map(|(op, _)| op.name())
            .collect();
        assert!(local.is_empty(), "this computer's hire calls: {local:?}");
        let methods = proposal_methods();
        for (name, on, from) in [
            ("this computer", &self.w.here, self.here_from),
            ("Workshop", &self.workshop, self.workshop_from),
        ] {
            let asked: Vec<String> = on.asked()[from..]
                .iter()
                .filter(|asked| asked.write || methods.contains(&asked.method.as_str()))
                .map(|asked| asked.method.clone())
                .collect();
            assert!(asked.is_empty(), "{name} was asked {asked:?}");
        }
    }

    /// Draws frames for a good while and checks that nothing of the
    /// proposal's was asked of Shed while the window rested. Shed's other
    /// lists, which this window can't reach, are tried again on their own.
    fn rests(&mut self) {
        let before = self.shed.asked().len();
        for _ in 0..4 {
            self.w.idle();
        }
        let methods = proposal_methods();
        let after: Vec<String> = self.shed.asked()[before..]
            .iter()
            .filter(|asked| asked.write || methods.contains(&asked.method.as_str()))
            .map(|asked| asked.method.clone())
            .collect();
        assert!(after.is_empty(), "asked while resting: {after:?}");
    }
}

#[test]
fn a_changed_hire_reads_and_hires_only_on_the_computer_that_filed_it() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    assert!(drawn(&f.w.rt, "Paired project"));
    assert!(!drawn(&f.w.rt, "Decoy"));
    assert_eq!(
        reads(&f.shed),
        Reads {
            folders: 1,
            personas: 1,
            models: 0,
            previews: 1
        }
    );
    f.change_first();
    // Every choice the form shows is Shed's.
    for words in ["Paired project", SECOND, "Paired SWE head"] {
        assert!(drawn(&f.w.rt, words), "{words}");
    }
    assert!(!drawn(&f.w.rt, "Decoy") && !drawn(&f.w.rt, "/decoy"));
    let form = changed_form(&f.w.rt).expect("the changed form");
    assert!(form.is_paired());
    assert_eq!(form.computer_name(), Some("Shed"));
    assert_eq!(count(&f.shed, Op::CoreChatHosts), 1);
    assert_eq!(
        reads(&f.shed),
        Reads {
            folders: 2,
            personas: 2,
            models: 1,
            previews: 2
        }
    );
    f.rests();
    assert!(changes(&f.shed).is_empty());
    f.hire();
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(without_drawn(&hires[0]), project_hire(&f.id, SECOND));
    // One more read of Shed's folders, just before the hire went.
    assert_eq!(reads(&f.shed).folders, 3);
    assert!(sent(&f.shed, Op::CoreAskAnswer).is_empty());
    f.rests();
    f.nothing_elsewhere();
}

#[test]
fn a_workspace_proposal_hires_its_head_with_no_start_folder() {
    let mut f = filed(workspace_decision(), enumerated(approved_project()));
    f.open_card();
    assert!(drawn(&f.w.rt, "Paired workspace"));
    f.change_first();
    assert!(drawn(&f.w.rt, "Paired workspace"));
    assert!(drawn(&f.w.rt, SPACE_ROOT));
    assert!(!drawn(&f.w.rt, "Decoy") && !drawn(&f.w.rt, "/decoy"));
    f.hire();
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert!(hires[0].get("start_folder").is_none(), "{}", hires[0]);
    assert_eq!(
        without_drawn(&hires[0]),
        json!({
            "name": NAME, "tag": NAME, "persona": "swe-head",
            "placement": {"role": "workspace_head", "workspace_id": SPACE},
            "harness": "opencode2", "model": {"provider": "anthropic", "model": MODEL},
            "purpose": PURPOSE, "proposal": f.id,
        })
    );
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    f.nothing_elsewhere();
}

#[test]
fn a_decline_and_an_approval_each_answer_shed_once_with_the_reviewed_revision() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    approvals::hit(&mut f.w, card::DECLINE, 0.);
    approvals::hit(&mut f.w, card::SEND_DECLINE, 0.);
    let shed = f.shed.clone();
    f.w.until("the decline at Shed", move |_| {
        !sent(&shed, Op::CoreAskAnswer).is_empty()
    });
    f.rests();
    let answers = sent(&f.shed, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["requestID"], json!(f.id));
    assert_eq!(answers[0]["answer"], "Decline");
    assert_eq!(answers[0]["expectedRevision"], 1);
    assert_eq!(changes(&f.shed), [Op::CoreAskAnswer.name()]);
    assert_eq!(
        count(&f.shed, Op::CoreAskGet),
        0,
        "a decline reads no outcome"
    );
    f.nothing_elsewhere();

    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    approvals::hit(&mut f.w, card::HIRE, 0.);
    let shed = f.shed.clone();
    f.w.until("the approval's outcome read at Shed", move |_| {
        count(&shed, Op::CoreAskGet) == 1
    });
    f.rests();
    let answers = sent(&f.shed, Op::CoreAskAnswer);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["requestID"], json!(f.id));
    assert_eq!(answers[0]["answer"], "Approve");
    assert_eq!(answers[0]["expectedRevision"], 1);
    assert_eq!(changes(&f.shed), [Op::CoreAskAnswer.name()]);
    assert!(sent(&f.shed, Op::CoreAgentHire).is_empty());
    f.nothing_elsewhere();
}

/// A refusal because Shed's store is busy proves nothing was written, but
/// the app never tries again by itself: one change each, the hire's and
/// the answer's.
#[test]
fn a_busy_refusal_on_shed_is_one_change_and_is_never_sent_again() {
    let busy = br#"{"code":"store_busy","message":"The store is busy."}"#;
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.shed
        .replace_with_refusal(Op::CoreAgentHire.name(), json!({}), busy);
    f.open_card();
    f.change_first();
    f.hire();
    f.rests();
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    f.nothing_elsewhere();

    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.shed
        .replace_with_refusal(Op::CoreAskAnswer.name(), json!({}), busy);
    f.open_card();
    approvals::hit(&mut f.w, card::HIRE, 0.);
    let shed = f.shed.clone();
    f.w.until("the approval at Shed", move |_| !changes(&shed).is_empty());
    f.rests();
    assert_eq!(changes(&f.shed), [Op::CoreAskAnswer.name()]);
    f.nothing_elsewhere();
}

/// A harness the form doesn't offer would turn into its first harness if
/// the form opened, so the card offers no Change first at all, though Shed
/// offers the proposal's model on that first harness.
#[test]
fn a_proposal_on_a_harness_the_form_lacks_has_no_change_first() {
    let mut decision = project_decision();
    decision["harness"] = json!("pi");
    let mut f = filed(decision, enumerated(approved_project()));
    f.open_card();
    assert!(rect_of(&f.w.rt, card::HIRE).is_some());
    assert!(rect_of(&f.w.rt, card::CHANGE).is_none());
    assert!(
        !f.w.rt
            .accessibility_action(card::CHANGE, Action::Click, None)
    );
    f.rests();
    assert_eq!(reads(&f.shed).models, 0);
    assert!(changed_form(&f.w.rt).is_none());
    assert!(changes(&f.shed).is_empty());
    f.nothing_elsewhere();
}

/// Another harness picked on the form reads Shed's models for it, once, and
/// the hire carries that harness and the one model Shed offers on it.
#[test]
fn a_harness_changed_on_the_form_hires_with_its_own_model() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    f.change_first();
    approvals::hit(&mut f.w, form::HARNESS, 0.);
    let claude = alfonso_core::model::harness_name("claude-code");
    pick(&mut f.w, &claude);
    let shed = f.shed.clone();
    f.w.until("Claude Code's models from Shed", move |rt| {
        reads(&shed).models == 2 && enabled(rt, form::HIRE)
    });
    f.rests();
    let asked: Vec<Value> = f
        .shed
        .asked()
        .into_iter()
        .filter(|asked| asked.method == Op::RoutingHeadChoices.name())
        .map(|asked| asked.params["harness"].clone())
        .collect();
    assert_eq!(asked, [json!("opencode2"), json!("claude-code")]);
    f.hire();
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    let mut expected = project_hire(&f.id, SECOND);
    expected["harness"] = json!("claude-code");
    expected["model"] = json!({"provider": "anthropic", "model": CLAUDE_MODEL});
    assert_eq!(without_drawn(&hires[0]), expected);
    f.nothing_elsewhere();
}

/// The project proposal, with no folder frozen in it.
fn project_decision_without_folder() -> Value {
    let mut decision = project_decision();
    decision
        .as_object_mut()
        .expect("a decision")
        .remove("start_folder");
    decision
}

/// Shed's reply to a hire, as its samples record `name`'s.
fn hire_reply(name: &str) -> Vec<u8> {
    bytes(&sample(name)["reply"])
}

impl Filed {
    /// Change first, by pointer, and waits for Shed to answer the form's
    /// first reads, whatever they make of the form.
    fn open_form(&mut self) {
        approvals::hit(&mut self.w, card::CHANGE, 0.);
        let shed = self.shed.clone();
        self.w
            .until("Shed's answers to the form's reads", move |rt| {
                changed_form(rt).is_some()
                    && shed.answered(Op::CoreChatHosts.name()) == 1
                    && shed.answered(Op::ProjectsEnumerate.name()) >= 2
                    && shed.answered(Op::CoreAgentPersonaChoices.name()) >= 2
                    && shed.answered(Op::RoutingHeadChoices.name()) >= 1
            });
        self.w.idle();
    }

    /// A press on the form's Hire while it can't hire: nothing is asked of
    /// Shed, not even the last read of its folders.
    fn hire_is_off(&mut self) {
        assert!(rect_of(&self.w.rt, form::HIRE).is_some(), "Hire is drawn");
        assert!(!enabled(&self.w.rt, form::HIRE), "Hire can't be pressed");
        let before = self.shed.asked().len();
        approvals::hit(&mut self.w, form::HIRE, 0.);
        self.w.rt.key(chord());
        self.w.idle();
        let methods = proposal_methods();
        let asked: Vec<String> = self.shed.asked()[before..]
            .iter()
            .filter(|asked| asked.write || methods.contains(&asked.method.as_str()))
            .map(|asked| asked.method.clone())
            .collect();
        assert!(asked.is_empty(), "a press on Hire asked {asked:?}");
    }
}

/// Cmd+Return, or Ctrl+Return off macOS: Hire from anywhere in the form.
fn chord() -> KeyEvent {
    KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ctrl: !cfg!(target_os = "macos"),
            logo: cfg!(target_os = "macos"),
            ..Mods::default()
        },
    }
}

/// One case of what Starts in makes of a project row Shed serves: its name,
/// the folder frozen in the decision, Shed's row, the words the row shows,
/// and, when Hire can be pressed, the folder the hire sends (`None` inside
/// for a private folder).
type StartsInCase = (
    &'static str,
    Option<&'static str>,
    Value,
    &'static str,
    Option<Option<&'static str>>,
);

/// What Starts in says of each project row Shed may serve, and whether the
/// form can hire from it: only explicitly approved folders count, and only
/// an explicit rootless row with no folder lists means a private folder.
#[test]
fn starts_in_takes_only_approved_folders_and_explicitly_rootless_rows() {
    let rootless = |extra: Value| {
        let mut row = json!({"projectId": PROJECT, "name": "Paired project", "rootless": true});
        for (name, value) in extra.as_object().expect("members") {
            row[name] = value.clone();
        }
        row
    };
    let private = alfonso_core::panes::hire::start::PRIVATE;
    let no_folders = alfonso_core::panes::hire::start::NO_FOLDERS;
    let unavailable = "This project isn't available on Shed.";
    let none_approved = "No approved folder on Shed.";
    let gone = "This folder isn't available on Shed.";
    let only = "The only approved folder on Shed.";
    // Each case: its name, the decision's frozen folder, Shed's row, what
    // the row says, and the folder a hire sends when Hire can be pressed.
    let cases: Vec<StartsInCase> = vec![
        (
            "rootless, lists omitted",
            None,
            rootless(json!({})),
            no_folders,
            Some(None),
        ),
        (
            "rootless, lists empty",
            None,
            rootless(json!({"roots": [], "rootRecords": []})),
            no_folders,
            Some(None),
        ),
        (
            "rootless, roots null",
            None,
            rootless(json!({"roots": null})),
            unavailable,
            None,
        ),
        (
            "rootless, records null",
            None,
            rootless(json!({"rootRecords": null})),
            unavailable,
            None,
        ),
        (
            "rootless, with a frozen folder",
            Some(SECOND),
            rootless(json!({})),
            unavailable,
            None,
        ),
        (
            "rootless, with a folder listed",
            None,
            rootless(json!({"roots": [FIRST], "rootRecords": [
                {"root": FIRST, "approval": {"state": "approved"}}]})),
            unavailable,
            None,
        ),
        (
            "not rootless, lists empty",
            None,
            project_with(&[]),
            none_approved,
            None,
        ),
        (
            "not rootless, lists omitted",
            None,
            json!({"projectId": PROJECT, "name": "Paired project"}),
            unavailable,
            None,
        ),
        (
            "unapproved folders",
            None,
            project_with(&[(FIRST, "unapproved"), (SECOND, "unapproved")]),
            none_approved,
            None,
        ),
        (
            "the frozen folder unapproved",
            Some(SECOND),
            project_with(&[(FIRST, "unapproved"), (SECOND, "unapproved")]),
            gone,
            None,
        ),
        (
            "the frozen folder revoked",
            Some(SECOND),
            project_with(&[(FIRST, "approved"), (SECOND, "revoked")]),
            gone,
            None,
        ),
        (
            "one folder approved",
            None,
            project_with(&[(FIRST, "approved"), (SECOND, "unapproved")]),
            only,
            Some(Some(FIRST)),
        ),
    ];
    for (case, frozen, row, says, hires) in cases {
        let mut decision = project_decision_without_folder();
        if let Some(frozen) = frozen {
            decision["start_folder"] = json!(frozen);
        }
        let mut f = filed(decision, enumerated(row));
        f.open_card();
        f.open_form();
        assert!(drawn(&f.w.rt, says), "{case}: {says}");
        assert!(
            !drawn(&f.w.rt, "Decoy") && !drawn(&f.w.rt, "/decoy"),
            "{case}"
        );
        if says == no_folders {
            assert!(drawn(&f.w.rt, private), "{case}");
        }
        if let Some(frozen) = frozen {
            assert!(drawn(&f.w.rt, frozen), "{case}: the frozen folder is kept");
        }
        match hires {
            None => {
                f.hire_is_off();
                assert_eq!(reads(&f.shed).folders, 2, "{case}");
                assert!(changes(&f.shed).is_empty(), "{case}");
            }
            Some(folder) => {
                assert!(enabled(&f.w.rt, form::HIRE), "{case}");
                f.hire();
                let hires = sent(&f.shed, Op::CoreAgentHire);
                assert_eq!(hires.len(), 1, "{case}");
                let mut expected = project_hire(&f.id, folder.unwrap_or_default());
                if folder.is_none() {
                    expected
                        .as_object_mut()
                        .expect("a request")
                        .remove("start_folder");
                }
                assert_eq!(without_drawn(&hires[0]), expected, "{case}");
                assert_eq!(reads(&f.shed).folders, 3, "{case}");
            }
        }
        f.rests();
        f.nothing_elsewhere();
    }
}

/// A workspace head works in the workspace's folder: only an approved,
/// nonblank root on Shed lets the form hire, and the hire sends none.
#[test]
fn works_in_takes_only_the_workspaces_approved_folder_on_shed() {
    let space = |root: Value, state: &str| {
        json!({"workspaceId": SPACE, "name": "Paired workspace", "root": root,
            "approval": {"state": state}})
    };
    let none_approved = "No approved workspace folder on Shed.";
    let unavailable = "This workspace isn't available on Shed.";
    for (case, workspaces, says, hires) in [
        (
            "approved",
            json!([space(json!(SPACE_ROOT), "approved")]),
            SPACE_ROOT,
            true,
        ),
        (
            "unapproved",
            json!([space(json!(SPACE_ROOT), "unapproved")]),
            none_approved,
            false,
        ),
        (
            "revoked",
            json!([space(json!(SPACE_ROOT), "revoked")]),
            none_approved,
            false,
        ),
        (
            "no folder",
            json!([space(Value::Null, "approved")]),
            none_approved,
            false,
        ),
        (
            "blank folder",
            json!([space(json!(" "), "approved")]),
            none_approved,
            false,
        ),
        ("not listed", json!([]), unavailable, false),
        (
            "listed twice",
            json!([
                space(json!(SPACE_ROOT), "approved"),
                space(json!("/other"), "approved")
            ]),
            unavailable,
            false,
        ),
    ] {
        let listing = bytes(&json!({"result": {
            "projects": [approved_project()], "workspaces": workspaces,
        }}));
        let mut f = filed(workspace_decision(), listing);
        f.open_card();
        f.open_form();
        assert!(drawn(&f.w.rt, says), "{case}: {says}");
        assert!(
            !drawn(&f.w.rt, "Decoy") && !drawn(&f.w.rt, "/decoy"),
            "{case}"
        );
        if hires {
            f.hire();
            let hires = sent(&f.shed, Op::CoreAgentHire);
            assert_eq!(hires.len(), 1, "{case}");
            assert!(hires[0].get("start_folder").is_none(), "{case}");
            assert_eq!(
                hires[0]["placement"],
                json!({"role": "workspace_head", "workspace_id": SPACE}),
                "{case}"
            );
        } else {
            f.hire_is_off();
            assert!(changes(&f.shed).is_empty(), "{case}");
        }
        f.rests();
        f.nothing_elsewhere();
    }
}

/// Nothing tells the app that Shed's folders changed: the form learns of it
/// only on its next read of them, here the one Change… makes. That read
/// keeps the frozen folder and offers only the folder still approved.
#[test]
fn a_folder_revoked_on_shed_shows_on_the_next_enumerate_and_never_silently() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    f.change_first();
    f.shed.replace_reply_when(
        Op::ProjectsEnumerate.name(),
        json!({}),
        &enumerated(project_with(&[(FIRST, "approved"), (SECOND, "revoked")])),
    );
    f.rests();
    assert_eq!(reads(&f.shed).folders, 2);
    assert!(enabled(&f.w.rt, form::HIRE), "no read, no change");
    approvals::hit(&mut f.w, form::START_CHANGE, 0.);
    let shed = f.shed.clone();
    f.w.until("Change…'s read of Shed's folders", move |rt| {
        shed.answered(Op::ProjectsEnumerate.name()) == 3
            && rect_of(rt, &form::folder_key(0)).is_some()
    });
    f.w.idle();
    assert_eq!(reads(&f.shed).folders, 3);
    assert!(drawn(&f.w.rt, "This folder isn't available on Shed."));
    assert!(!enabled(&f.w.rt, form::HIRE));
    // The picker offers only the folder Shed still approves.
    assert!(rect_of(&f.w.rt, &form::folder_key(1)).is_none());
    // Closed, the row still shows the frozen folder: nothing replaced it.
    f.w.rt.key(KeyEvent::from(Key::Escape));
    f.w.idle();
    assert!(rect_of(&f.w.rt, &form::folder_key(0)).is_none());
    assert!(drawn(&f.w.rt, SECOND), "the frozen folder stays in sight");
    assert!(drawn(&f.w.rt, "This folder isn't available on Shed."));
    f.hire_is_off();
    // Change… again reads once more, and the folder picked there hires.
    approvals::hit(&mut f.w, form::START_CHANGE, 0.);
    let shed = f.shed.clone();
    f.w.until("Change…'s second read of Shed's folders", move |rt| {
        shed.answered(Op::ProjectsEnumerate.name()) == 4
            && rect_of(rt, &form::folder_key(0)).is_some()
    });
    approvals::hit(&mut f.w, &form::folder_key(0), 0.);
    f.w.until("the approved folder picked", |rt| enabled(rt, form::HIRE));
    f.hire();
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(without_drawn(&hires[0]), project_hire(&f.id, FIRST));
    assert_eq!(reads(&f.shed).folders, 5);
    f.rests();
    f.nothing_elsewhere();
}

/// The read just before the hire goes sees a folder revoked since the form
/// read them: nothing is hired, and the form says why.
#[test]
fn the_last_read_before_the_hire_stops_it_when_the_folder_was_revoked() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    f.change_first();
    f.shed.replace_reply_when(
        Op::ProjectsEnumerate.name(),
        json!({}),
        &enumerated(project_with(&[(FIRST, "approved"), (SECOND, "revoked")])),
    );
    approvals::hit(&mut f.w, form::HIRE, 0.);
    let shed = f.shed.clone();
    f.w.until("the last read of Shed's folders", move |rt| {
        shed.answered(Op::ProjectsEnumerate.name()) == 3
            && drawn(rt, "This folder isn't available on Shed.")
    });
    f.rests();
    assert!(sent(&f.shed, Op::CoreAgentHire).is_empty());
    assert!(changes(&f.shed).is_empty());
    assert!(drawn(&f.w.rt, SECOND));
    f.hire_is_off();
    f.nothing_elsewhere();
}

/// Shed not offering a read, or failing it, leaves the form unable to hire
/// and reads nothing again by itself.
#[test]
fn a_read_shed_does_not_offer_or_fails_leaves_hire_off() {
    use alfonso_core::wire::conn::PairedError;
    let failed = br#"{"code":"store_error","message":"The read failed."}"#;
    for (case, method, refused) in [
        ("folders not offered", Op::ProjectsEnumerate, false),
        ("folders failed", Op::ProjectsEnumerate, true),
        ("personas not offered", Op::CoreAgentPersonaChoices, false),
        ("models not offered", Op::RoutingHeadChoices, false),
        ("models failed", Op::RoutingHeadChoices, true),
    ] {
        let mut f = filed(project_decision(), enumerated(approved_project()));
        let pattern = match method {
            Op::RoutingHeadChoices => json!({"harness": "opencode2"}),
            _ => json!({}),
        };
        if refused {
            f.shed.replace_with_refusal(method.name(), pattern, failed);
        } else {
            f.shed
                .replace_answer(method.name(), pattern, Err(PairedError::OperationNotShared));
        }
        f.open_card();
        f.open_form();
        if method == Op::ProjectsEnumerate {
            assert!(
                drawn(&f.w.rt, "Couldn't read the folders on Shed."),
                "{case}"
            );
        }
        f.hire_is_off();
        f.rests();
        assert_eq!(
            reads(&f.shed),
            Reads {
                folders: 2,
                personas: 2,
                models: 1,
                previews: 2
            },
            "{case}: one read for the card and one for the form, each"
        );
        assert!(changes(&f.shed).is_empty(), "{case}");
        f.nothing_elsewhere();
    }
}

/// Reads still on their way are not asked again, and Hire waits for them;
/// their late answers then make the form ready with no read more.
#[test]
fn late_answers_are_waited_for_and_never_asked_twice() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    f.shed.hold();
    approvals::hit(&mut f.w, card::CHANGE, 0.);
    f.w.until("the form reading", |rt| changed_form(rt).is_some());
    f.rests();
    assert!(drawn(&f.w.rt, alfonso_core::panes::hire::start::READING));
    let held = reads(&f.shed);
    assert_eq!(
        held,
        Reads {
            folders: 2,
            personas: 2,
            models: 1,
            previews: 2
        }
    );
    f.hire_is_off();
    f.shed.answer();
    f.w.until("the late answers", |rt| enabled(rt, form::HIRE));
    f.rests();
    assert_eq!(reads(&f.shed), held);

    // The last read before the hire answers too late: the press expires,
    // and its late answer hires nothing.
    f.shed.hold();
    approvals::hit(&mut f.w, form::HIRE, 0.);
    f.w.until("Checking folders…", |rt| {
        drawn(rt, alfonso_core::panes::hire::start::CHECKING)
    });
    f.w.rt.frame(11.);
    f.w.until("the expired check", |rt| {
        drawn(rt, alfonso_core::panes::hire::start::CHECK_EXPIRED)
    });
    f.shed.answer();
    f.rests();
    assert_eq!(reads(&f.shed).folders, 3);
    assert!(sent(&f.shed, Op::CoreAgentHire).is_empty());
    assert!(changes(&f.shed).is_empty());
    f.nothing_elsewhere();
}

/// One read for each trigger: the card's, the form's, the read before the
/// hire, and after a definitive refusal one more read of the folders, for
/// a folder refusal only. A failed step, and any other refusal, reads
/// nothing.
#[test]
fn a_refused_hire_reads_again_only_what_its_refusal_names() {
    let refused = |code: &str| bytes(&json!({"result": {"state": "refused", "code": code}}));
    let folder_codes = [
        ("folder_missing", false),
        ("folder_not_approved", false),
        ("folder_not_on_this_computer", false),
        ("workspace_root_not_approved", true),
        ("workspace_root_not_on_this_computer", true),
        ("workspace_root_unset", true),
    ];
    for (code, workspace) in folder_codes {
        let decision = if workspace {
            workspace_decision()
        } else {
            project_decision()
        };
        let mut f = filed(decision, enumerated(approved_project()));
        f.shed
            .replace_reply_when(Op::CoreAgentHire.name(), json!({}), &refused(code));
        f.open_card();
        f.change_first();
        f.hire();
        let shed = f.shed.clone();
        f.w.until("the refusal's read of Shed's folders", move |_| {
            shed.answered(Op::ProjectsEnumerate.name()) == 4
        });
        f.rests();
        assert_eq!(
            reads(&f.shed),
            Reads {
                folders: 4,
                personas: 2,
                models: 1,
                previews: 2
            },
            "{code}"
        );
        assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()], "{code}");
        f.nothing_elsewhere();
    }
    for (case, reply) in [
        (
            "a failed step naming a folder",
            hire_reply("recheck-folder-missing"),
        ),
        (
            "a failed step naming a model",
            hire_reply("recheck-model-not-offered"),
        ),
        ("a failed start", hire_reply("hire-start-failed")),
        ("the proposal closed", refused("proposal_not_open")),
        ("a store error", refused("store_error")),
    ] {
        let mut f = filed(project_decision(), enumerated(approved_project()));
        f.shed
            .replace_reply_when(Op::CoreAgentHire.name(), json!({}), &reply);
        f.open_card();
        f.change_first();
        f.hire();
        f.rests();
        assert_eq!(
            reads(&f.shed),
            Reads {
                folders: 3,
                personas: 2,
                models: 1,
                previews: 2
            },
            "{case}"
        );
        assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()], "{case}");
        f.nothing_elsewhere();
    }
}

/// The only model Shed offers on OpenCode once it has refused the one the
/// proposal names.
const FRESH_MODEL: &str = "claude-fresh-paired";

/// The models the open dialog lists, each by its spoken label.
fn listed_models(rt: &Runtime<App>) -> Vec<String> {
    rt.elements()
        .into_iter()
        .filter(|element| {
            !element.exiting
                && element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("model-choice-"))
        })
        .filter_map(|element| element.label)
        .collect()
}

/// Refused on its first dispatch because Shed no longer offers its model,
/// the form reads Shed's models once, and none of its folders. That read
/// picks no model by itself, so Hire stays off until the person picks one
/// it offers, here with the keyboard alone, and the pick sends nothing.
#[test]
fn a_model_refusal_reads_the_models_once_and_waits_for_a_fresh_pick() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.w.rt.window_focus(true);
    f.shed.replace_reply_when(
        Op::CoreAgentHire.name(),
        json!({}),
        &bytes(&json!({"result": {"state": "refused", "code": "model_not_offered"}})),
    );
    f.open_card();
    f.change_first();
    f.shed.replace_reply_when(
        Op::RoutingHeadChoices.name(),
        json!({"harness": "opencode2"}),
        &models("thalamus-harness", &[FRESH_MODEL]),
    );
    f.hire();
    let shed = f.shed.clone();
    f.w.until("the refusal's read of Shed's models", move |_| {
        shed.answered(Op::RoutingHeadChoices.name()) == 2
    });
    f.rests();
    let refused = Reads {
        folders: 3,
        personas: 2,
        models: 2,
        previews: 2,
    };
    assert_eq!(reads(&f.shed), refused);
    f.hire_is_off();
    tab_to(&mut f.w, form::MODEL);
    press_return(&mut f.w);
    let rows = listed_models(&f.w.rt);
    assert_eq!(rows.len(), 1, "only the freshly offered model: {rows:?}");
    let fresh = rows[0].split(',').next().unwrap().to_owned();
    assert_eq!(
        crate::dialog::choose_model::picked(&f.w.rt.state, crate::state::FIRST).as_ref(),
        Some(&fresh),
        "the list's one model is picked for Return"
    );
    press_return(&mut f.w);
    f.w.until("Hire, once a fresh model is picked", |rt| {
        enabled(rt, form::HIRE)
    });
    assert!(
        f.w.rt.elements().iter().any(|element| {
            !element.exiting
                && element.key.as_deref() == Some(form::MODEL)
                && element
                    .label
                    .as_deref()
                    .is_some_and(|label| label.ends_with(fresh.as_str()))
        }),
        "the Model field shows {fresh}"
    );
    f.rests();
    assert_eq!(reads(&f.shed), refused);
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    f.nothing_elsewhere();

    // Only a second press can submit the newly offered model. This is a
    // changed request, not a retry of the refusal under its original key.
    // The paired recorder's idle frames advance no time. Separate the two
    // presses of Hire on the window clock so this isn't a double click.
    for _ in 0..20 {
        f.w.rt.frame(0.05);
    }
    f.shed.replace_reply_when(
        Op::CoreAgentHire.name(),
        json!({}),
        &hire_reply("hire-change-first-paired-desktop"),
    );
    approvals::hit(&mut f.w, form::HIRE, 0.);
    let shed = f.shed.clone();
    f.w.until("the second hire at Shed", move |_| {
        shed.answered(Op::CoreAgentHire.name()) == 2
    });
    f.rests();
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(hires.len(), 2);
    assert_ne!(hires[0]["request_key"], hires[1]["request_key"]);
    let mut expected = project_hire(&f.id, SECOND);
    assert_eq!(without_drawn(&hires[0]), expected);
    expected["model"]["model"] = json!(FRESH_MODEL);
    assert_eq!(without_drawn(&hires[1]), expected);
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name(); 2]);
    f.nothing_elsewhere();
}

/// Try again after a failed step sends the identical request, after one
/// more read of the folders. Refused then for its model, that refusal
/// proves nothing of the first attempt: the hire stays unconfirmed, and
/// nothing is read by itself.
#[test]
fn a_model_refusal_of_an_identical_retry_keeps_the_hire_unconfirmed() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.shed.replace_reply_when(
        Op::CoreAgentHire.name(),
        json!({}),
        &hire_reply("hire-start-failed"),
    );
    f.open_card();
    f.change_first();
    f.hire();
    f.w.until("Try again", |rt| enabled(rt, form::RETRY));
    f.shed.replace_reply_when(
        Op::CoreAgentHire.name(),
        json!({}),
        &bytes(&json!({"result": {"state": "refused", "code": "model_not_offered"}})),
    );
    approvals::hit(&mut f.w, form::RETRY, 0.);
    let shed = f.shed.clone();
    f.w.until("the retry at Shed", move |_| {
        shed.answered(Op::CoreAgentHire.name()) == 2
    });
    f.rests();
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(hires.len(), 2);
    assert_eq!(hires[0], hires[1], "the identical request, key and all");
    assert_eq!(
        reads(&f.shed),
        Reads {
            folders: 4,
            personas: 2,
            models: 1,
            previews: 2
        }
    );
    assert!(drawn(
        &f.w.rt,
        "The hire hasn't been confirmed. Check the list of Fonsos before trying again."
    ));
    assert!(sent(&f.shed, Op::CoreAskAnswer).is_empty());
    f.nothing_elsewhere();
}

/// Which element holds the keyboard, by key.
fn focused(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

/// Tab until the keyboard reaches `wanted`.
fn tab_to(w: &mut Paired, wanted: &str) {
    for _ in 0..40 {
        if focused(&w.rt).as_deref() == Some(wanted) {
            return;
        }
        w.rt.key(KeyEvent::from(Key::Tab));
        w.rt.frame(0.);
    }
    panic!(
        "the keyboard never reached {wanted}; it is on {:?}",
        focused(&w.rt)
    );
}

/// Return on what holds the keyboard, and frames after it.
fn press_return(w: &mut Paired) {
    w.rt.key(KeyEvent::from(Key::Enter));
    w.idle();
}

/// The keyboard alone changes the proposal and hires: Tab to Change first
/// and Return, then Tab to Hire and Return, or the hire chord from anywhere
/// in the form.
#[test]
fn the_keyboard_alone_changes_and_hires_on_shed() {
    for by_chord in [false, true] {
        let mut f = filed(project_decision(), enumerated(approved_project()));
        f.w.rt.window_focus(true);
        f.open_card();
        tab_to(&mut f.w, card::CHANGE);
        press_return(&mut f.w);
        f.w.until("the changed form, able to hire", |rt| {
            enabled(rt, form::HIRE)
        });
        f.w.idle();
        if by_chord {
            f.w.rt.key(chord());
            f.w.idle();
        } else {
            tab_to(&mut f.w, form::HIRE);
            press_return(&mut f.w);
        }
        let shed = f.shed.clone();
        f.w.until("the hire at Shed", move |_| {
            !sent(&shed, Op::CoreAgentHire).is_empty()
        });
        f.rests();
        let hires = sent(&f.shed, Op::CoreAgentHire);
        assert_eq!(hires.len(), 1, "chord: {by_chord}");
        assert_eq!(without_drawn(&hires[0]), project_hire(&f.id, SECOND));
        assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
        f.nothing_elsewhere();
    }
}

/// A screen reader's activations do what the pointer's presses do: Change
/// first opens the form, and Hire hires once, on Shed.
#[test]
fn assistive_activations_change_and_hire_on_shed() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    assert!(
        f.w.rt
            .accessibility_action(card::CHANGE, Action::Click, None)
    );
    f.w.until("the changed form, able to hire", |rt| {
        enabled(rt, form::HIRE)
    });
    f.w.idle();
    crate::source::screen_reader::played::person_agrees(&mut f.w.rt);
    assert!(f.w.rt.accessibility_action(form::HIRE, Action::Click, None));
    f.w.idle();
    assert!(
        sent(&f.shed, Op::CoreAgentHire).is_empty(),
        "hired before the person confirmed it"
    );
    assert!(f.w.rt.accessibility_action(form::HIRE, Action::Click, None));
    let shed = f.shed.clone();
    f.w.until("the hire at Shed", move |_| {
        !sent(&shed, Op::CoreAgentHire).is_empty()
    });
    f.rests();
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(without_drawn(&hires[0]), project_hire(&f.id, SECOND));
    f.nothing_elsewhere();
}

/// A window that only looks sends nothing: neither the card's answer nor
/// the form's hire, nor the read the hire would start with.
#[test]
fn a_window_that_only_looks_answers_and_hires_nothing() {
    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    f.w.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    approvals::hit(&mut f.w, card::HIRE, 0.);
    f.rests();
    assert!(changes(&f.shed).is_empty());
    f.nothing_elsewhere();

    let mut f = filed(project_decision(), enumerated(approved_project()));
    f.open_card();
    f.change_first();
    f.w.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    approvals::hit(&mut f.w, form::HIRE, 0.);
    f.w.rt.key(chord());
    assert!(f.w.rt.accessibility_action(form::HIRE, Action::Click, None));
    f.rests();
    assert!(changes(&f.shed).is_empty());
    assert_eq!(reads(&f.shed).folders, 2, "no read before a hire");
    f.nothing_elsewhere();
}

/// The Catalog persona the proposal names, by package and version.
const PACKAGE: &str = "@cortexkit/hire-persona";

/// A proposal of the Catalog persona, with the lists to pick from that the
/// persona's samples record.
fn catalog_decision() -> Value {
    let samples: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/hire-persona-v1.10/samples.json"
    ))
    .expect("the pinned samples");
    let mut decision = project_decision();
    decision["persona"] = json!({"package": PACKAGE, "version": "1.0.0"});
    decision["picks"] =
        samples["catalog-card-with-picks"]["reply"]["result"][0]["hireDecision"]["picks"].clone();
    decision
}

/// The proposal's own Catalog package is installed on Shed too. Its row
/// on the form shows the picks made on the card but can't hire, since
/// only the card installs it; the installed choice hires with its package
/// alone, and going back to the proposal's row shows the picks again.
#[test]
fn a_catalog_proposal_hires_only_from_its_installed_choice_on_the_form() {
    let mut f = filed(catalog_decision(), enumerated(approved_project()));
    let choices = json!({"result": {"choices": [
        {"id": "swe-head", "title": "Paired SWE head", "source": {"kind": "builtin"},
            "description": "", "selectable": true, "default": true},
        {"id": PACKAGE, "title": "Paired hire persona", "description": "", "selectable": true,
            "source": {"kind": "catalog", "package": PACKAGE, "version": "1.0.0"}},
    ]}});
    f.shed.replace_reply_when(
        Op::CoreAgentPersonaChoices.name(),
        json!({}),
        &bytes(&choices),
    );
    f.shed.reply_when(
        Op::CoreAgentConfiguration.name(),
        json!({"personaId": PACKAGE}),
        bytes(&json!({"result": {
            "persona": {"id": PACKAGE, "version": "1.0.0"},
            "capabilities": [], "flows": [], "skills": [],
        }})),
    );
    f.open_card();
    approvals::hit(&mut f.w, &card::pick_key("calendar", "cal-personal"), 0.);
    approvals::hit(&mut f.w, &card::pick_key("digest", "room-updates"), 0.);
    f.open_form();
    let picks = [
        "Calendars this pack may read: Personal (iCloud)",
        "Room for the daily digest: Updates",
    ];
    let proposal_row = |f: &mut Filed| {
        for words in picks {
            assert!(drawn(&f.w.rt, words), "{words}");
        }
        assert!(drawn(&f.w.rt, alfonso_core::panes::hire::PROPOSED_CATALOG));
        f.hire_is_off();
    };
    proposal_row(&mut f);
    let take = |f: &mut Filed, row: &str| {
        approvals::hit(&mut f.w, form::PERSONA, 0.);
        f.w.until("the personas to pick from", |rt| {
            rect_of(rt, form::PROPOSAL_PERSONA).is_some()
        });
        approvals::hit(&mut f.w, row, 0.);
        f.w.until("the form again", |rt| {
            rect_of(rt, form::PROPOSAL_PERSONA).is_none() && changed_form(rt).is_some()
        });
        f.w.idle();
    };
    let installed = form::persona_key(1);
    take(&mut f, &installed);
    assert!(!drawn(&f.w.rt, alfonso_core::panes::hire::PROPOSED_CATALOG));
    f.w.until("Hire for the installed choice", |rt| {
        enabled(rt, form::HIRE)
    });
    take(&mut f, form::PROPOSAL_PERSONA);
    proposal_row(&mut f);
    take(&mut f, &installed);
    f.w.until("Hire for the installed choice", |rt| {
        enabled(rt, form::HIRE)
    });
    f.hire();
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["persona"]["package"], PACKAGE);
    assert_eq!(hires[0]["proposal"], json!(f.id));
    for member in ["configuration", "picks", "persona_digest"] {
        assert!(hires[0].get(member).is_none(), "{member}: {}", hires[0]);
    }
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    f.nothing_elsewhere();
}

/// This computer's own registry, for a proposal filed here.
const LOCAL_REGISTRY: &[u8] = br#"{"result":{
    "projects":[{"projectId":"remote-project","name":"Local project",
        "roots":["/local/one","/local/two"],
        "rootRecords":[{"root":"/local/one","approval":{"state":"approved"}},
            {"root":"/local/two","approval":{"state":"approved"}}]}]}}"#;

/// This computer's answers for a proposal filed here: the samples'.
fn here_answers(local: &Local, op: Op, params: Value) -> Result<Vec<u8>, CallError> {
    local.borrow_mut().push((op, params.clone()));
    let reply = match op {
        Op::CoreAgentPersonaChoices => sample("persona-choices-before-hire")["reply"].clone(),
        Op::RoutingHeadChoices => json!({"result": {
            "catalog_version": "1", "runner_module": params["runner_module"],
            "models": [{"provider": "anthropic", "model": MODEL, "service_tiers": ["standard"]}],
        }}),
        Op::CoreAgentConfiguration => json!({"result": {
            "persona": {"id": "@cortexkit/persona-swe-head"},
            "capabilities": [], "flows": [], "skills": [],
        }}),
        Op::CoreAgentHire => sample("hire-change-first-paired-desktop")["reply"].clone(),
        _ => {
            return Err(CallError::NotSent(
                std::io::Error::other("no such answer").into(),
            ));
        }
    };
    Ok(bytes(&reply))
}

/// A proposal filed on this computer keeps this computer's registry, its
/// folder picker and its own calls, though Shed is paired and holds a
/// project under the same id: Change… opens the local folders with no
/// read, and the hire goes here, with nothing asked of Shed.
#[test]
fn a_proposal_filed_here_keeps_this_computers_folders_and_calls() {
    use alfonso_core::wire::snapshot::Update;
    let (mut w, workshop, shed) = with_shed(
        &json!({"result": []}),
        &json!({"result": []}),
        hiring_computer(),
    );
    answers_as_shed(&shed, enumerated(approved_project()));
    let local = Local::default();
    let calls = local.clone();
    let mut list = sample("ask-list-open-proposals")["reply"].clone();
    let mut row = list["result"][0].take();
    let mut decision = project_decision();
    // The persona that this computer's list offers.
    decision["persona"] = json!("@cortexkit/persona-swe-head");
    decision["start_folder"] = json!("/local/two");
    row["hireDecision"] = decision;
    list["result"] = json!([row]);
    let id = ids(&list)[0].clone();
    let (mut rows, _) = asks::pending(&bytes(&list)).expect("the proposal");
    w.rt.update(move |s, _| {
        s.data.computers.inventory = Some(named());
        s.data.sign_ins_transport_epoch = Some(1);
        s.data.projects.registry = Some(
            alfonso_core::wire::projects::listing(LOCAL_REGISTRY).expect("the local registry"),
        );
        s.data.agent_dialogs.calls =
            Some(Box::new(move |op, params| here_answers(&calls, op, params)));
        let row = &mut rows[0];
        row.ask.agent = s.windows.first().focus.to_string();
        row.head_agent = Some(row.ask.agent.clone());
        row.ask.at = s.model.now;
        s.model.asks.push(row.ask.clone());
        s.data.asks.apply(Update::All { rows, at: None });
        card::full_listing(&mut s.data, None);
    });
    let (shed_from, workshop_from, here_from) = (
        shed.asked().len(),
        workshop.asked().len(),
        w.here.asked().len(),
    );
    let opening = id.clone();
    w.rt.update(move |s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        assert!(crate::panes::ask_dialog::open(
            s,
            By::Itself(s.windows.first_id()),
            &opening
        ));
    });
    w.until("the card", |rt| rect_of(rt, card::CHANGE).is_some());
    w.idle();
    approvals::hit(&mut w, card::CHANGE, 0.);
    w.until("the changed form, able to hire", |rt| {
        enabled(rt, form::HIRE)
    });
    w.idle();
    assert!(drawn(&w.rt, "Local project"));
    assert!(drawn(&w.rt, "/local/two"));
    assert!(!changed_form(&w.rt).expect("the form").is_paired());
    approvals::hit(&mut w, form::START_CHANGE, 0.);
    w.until("this computer's folders to pick from", |rt| {
        rect_of(rt, &form::folder_key(0)).is_some()
    });
    approvals::hit(&mut w, &form::folder_key(0), 0.);
    w.until("the first local folder picked", |rt| {
        enabled(rt, form::HIRE)
    });
    approvals::hit(&mut w, form::HIRE, 0.);
    let sent_here = local.clone();
    w.until("the hire here", move |_| {
        sent_here
            .borrow()
            .iter()
            .any(|(op, _)| *op == Op::CoreAgentHire)
    });
    w.idle();
    let hires: Vec<Value> = local
        .borrow()
        .iter()
        .filter(|(op, _)| *op == Op::CoreAgentHire)
        .map(|(_, params)| params.clone())
        .collect();
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["start_folder"], "/local/one");
    assert_eq!(hires[0]["proposal"], json!(id));
    assert!(
        !local
            .borrow()
            .iter()
            .any(|(op, _)| *op == Op::CoreAskAnswer || *op == Op::ProjectsEnumerate)
    );
    let methods = proposal_methods();
    for (name, on, from) in [
        ("Shed", &shed, shed_from),
        ("Workshop", &workshop, workshop_from),
    ] {
        let asked: Vec<String> = on.asked()[from..]
            .iter()
            .filter(|asked| asked.write || methods.contains(&asked.method.as_str()))
            .map(|asked| asked.method.clone())
            .collect();
        assert!(asked.is_empty(), "{name} was asked {asked:?}");
    }
    assert_eq!(
        w.here.asked()[here_from..]
            .iter()
            .filter(|asked| asked.method == Op::ProjectsEnumerate.name())
            .count(),
        0,
        "the picker reads nothing"
    );
}
