//! A hire proposal that the paired computer Shed filed, seen from two
//! windows, and the ways an opening of it goes out of date: its link lost
//! or replaced, the proposal withdrawn, listed by another computer, or
//! replaced under the same id, and presses held or focused while something
//! changed. One window at most holds the proposal. A second window that
//! asks for it brings that window forward, or, when it can't while a check
//! or a hire is under way, only watches. Nothing is answered or hired
//! twice, and a reply reaches only the opening that sent it. An Alfonso is
//! the app's word for one of the person's agents; the proposal is a head
//! Alfonso's, asking to hire another.
//!
//! As in the routing tests beside this file, an answer is counted as
//! Prefrontal's `ask.persist_answer` (the app's `Op::CoreAskAnswer`) and an
//! edited hire as an `agent.hire` naming the proposal. On a paired computer
//! each is one `link.change`, which the recorder marks as a write.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use alfonso_core::gate::Gate;
use alfonso_core::one_holder::Activation;
use alfonso_core::wire::Op;
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::snapshot::Update;
use rune::{ElementInfo, Key, KeyEvent, Mods};
use subc_client_rs::CallError;

use super::*;
use crate::dialog::Dialog;
use crate::dialog::hire as form;
use crate::dialog::hire::scenes::sample;
use crate::dialog::one_holder::{AskKey, By, answer_raises, take_raised};
use crate::panes::ask_dialog::proposal as card;
use crate::screen_tests::window_draws::in_window;
use crate::screen_tests::{click, rect_of, settle};

/// Shed's project and workspace.
const PROJECT: &str = "remote-project";
const SPACE: &str = "remote-space";
/// The proposal's name and purpose.
const NAME: &str = "paired-triage";
const PURPOSE: &str = "Triage new GitHub issues for this project.";
/// Shed's two approved folders of the project, in the order it lists them.
const FIRST: &str = "/paired/first";
const SECOND: &str = "/paired/second";
/// The model the proposal names, which Shed offers on OpenCode.
const MODEL: &str = "claude-opus-4-7";

/// What a card or a changed form says once it can no longer act, each also
/// the end of its dialog's spoken label.
const REOPEN: &str = "Reopen the proposal to review it again.";
const CLOSED: &str = "This proposal is closed.";
const WAITING: &str = "Waiting for the answer\u{2026}";
const UNCONFIRMED: &str =
    "The hire hasn't been confirmed. Check the list of Fonsos before trying again.";
/// The changed form's Making page while the hire is on its way, and once
/// Shed says it started.
const MAKING: &str = "Making paired-triage\u{2026}";
const HIRED: &str = "paired-triage is hired.";
const CHECKING: &str = alfonso_core::panes::hire::start::CHECKING;

/// A reply body no decoder can read.
const UNREADABLE: &[u8] = b"not a reply this app can read";

/// What this computer's own hire calls were, by operation and parameters.
type Local = Rc<RefCell<Vec<(Op, Value)>>>;

/// This computer's answers to the dialogs' calls. Every call is kept, so a
/// test sees which came here. It takes an answer to a proposal filed here,
/// with `answered` as Prefrontal's reply, and holds nothing else.
fn this_computer(
    local: &Local,
    answered: &[u8],
    op: Op,
    params: Value,
) -> Result<Vec<u8>, CallError> {
    local.borrow_mut().push((op, params));
    match op {
        Op::CoreAskAnswer => Ok(answered.to_vec()),
        _ => Err(CallError::NotSent(
            std::io::Error::other("this computer holds no such answer").into(),
        )),
    }
}

/// Prefrontal's recorded reply to an answer that it took, for `agent`.
fn persisted(agent: &str) -> Vec<u8> {
    bytes(&fed(
        include_str!("../../../../fixtures/fed-app-reads-v1/ask.persist_answer.json"),
        agent,
        "",
    ))
}

/// A proposal to hire into Shed's project, starting in its second folder.
fn project_decision() -> Value {
    json!({
        "action": "hire", "name": NAME, "tag": NAME, "persona": "swe-head",
        "placement": {"hire": true, "project_id": PROJECT},
        "harness": "opencode2", "model": {"provider": "anthropic", "model": MODEL},
        "purpose": PURPOSE, "start_folder": SECOND,
    })
}

/// A proposal of a head for Shed's workspace that reports to the Alfonso
/// `head`: a placement this app can't read, so the card can answer the
/// proposal but not change it.
fn unreadable_placement(head: &str) -> Value {
    json!({
        "action": "hire", "name": NAME, "tag": NAME, "persona": "swe-head",
        "placement": {"role": "workspace_head", "workspace_id": SPACE, "reports_to": head},
        "harness": "opencode2", "model": {"provider": "anthropic", "model": MODEL},
        "purpose": PURPOSE,
    })
}

/// A list of pending asks holding only a proposal of `decision`, asked by
/// the focused Alfonso, as Prefrontal's samples record one.
fn listing(decision: Value) -> Value {
    let mut list = sample("ask-list-open-proposals")["reply"].clone();
    let mut row = list["result"][0].take();
    row["askerAgentID"] = json!(focus_agent());
    row["hireDecision"] = decision;
    list["result"] = json!([row]);
    list
}

/// `list` with its proposal changed in place: one revision on, and named
/// `name`.
fn revised(list: &Value, name: &str) -> Value {
    let mut list = list.clone();
    let row = &mut list["result"][0];
    row["revision"] = json!(2);
    row["hireDecision"]["name"] = json!(name);
    row["hireDecision"]["tag"] = json!(name);
    list
}

/// A list that holds no asks.
fn nothing_listed() -> Value {
    json!({"result": []})
}

/// Shed's answer to `enumerate`: its project with both folders approved,
/// and its workspace.
fn enumerated() -> Vec<u8> {
    bytes(&json!({"result": {
        "projects": [{
            "projectId": PROJECT, "name": "Paired project", "roots": [FIRST, SECOND],
            "rootRecords": [
                {"root": FIRST, "approval": {"state": "approved"}},
                {"root": SECOND, "approval": {"state": "approved"}},
            ],
        }],
        "workspaces": [{
            "workspaceId": SPACE, "name": "Paired workspace", "root": "/paired/space",
            "approval": {"state": "approved"},
        }],
    }}))
}

/// Makes `shed` answer the card's and the form's reads, the hire, and the
/// outcome read of an approval.
fn answers_as_shed(shed: &Recorder) {
    let choices = json!({"result": {"choices": [
        {"id": "swe-head", "title": "Paired SWE head", "source": {"kind": "builtin"},
            "description": "", "selectable": true, "default": true},
    ]}});
    let models = json!({"result": {
        "catalog_version": "1", "runner_module": "thalamus-harness",
        "models": [{"provider": "anthropic", "model": MODEL, "service_tiers": ["standard"]}],
    }});
    let preview = json!({"result": {
        "persona": {"id": "swe-head"}, "capabilities": [], "flows": [], "skills": [],
    }});
    shed.reply(Op::ProjectsEnumerate.name(), enumerated())
        .reply(Op::CoreAgentPersonaChoices.name(), bytes(&choices))
        .reply_when(
            Op::RoutingHeadChoices.name(),
            json!({"harness": "opencode2"}),
            bytes(&models),
        )
        .reply_when(
            Op::CoreAgentConfiguration.name(),
            json!({"personaId": "swe-head"}),
            bytes(&preview),
        )
        .reply(
            Op::CoreAgentHire.name(),
            bytes(&sample("hire-change-first-paired-desktop")["reply"]),
        )
        .reply(
            Op::CoreAskGet.name(),
            bytes(&sample("ask-answered-hire-started")["reply"]),
        );
}

/// Shed's computer as a new link reaches it, listing `list` and answering
/// as Shed does.
fn shed_again(list: &Value) -> Arc<Recorder> {
    let shed = hiring_computer();
    takes_writes(&shed);
    lists_asks(&shed, list);
    answers_as_shed(&shed);
    shed
}

/// The computer list, naming Workshop, and Shed as `shed`.
pub(super) fn named(shed: &str) -> Inventory {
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
        devices: vec![device(SHED, shed), device(WORKSHOP, "Workshop")],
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

/// The proposal's reads and every write a computer was asked from its
/// `from`th call on, by method.
fn proposal_calls(on: &Recorder, from: usize) -> Vec<String> {
    let methods = proposal_methods();
    on.asked()[from..]
        .iter()
        .filter(|asked| asked.write || methods.contains(&asked.method.as_str()))
        .map(|asked| asked.method.clone())
        .collect()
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

/// The link number the window holds for the paired computer `fingerprint`.
fn binding(rt: &Runtime<App>, fingerprint: &str) -> Option<u64> {
    rt.state
        .data
        .computer_bindings
        .get(fingerprint)
        .map(|link| link.number)
}

/// Whether `words` are drawn, and the dialog that draws them ends its
/// spoken label with them, as the card and the changed form say why they
/// can't act.
fn says(drawn: &[ElementInfo], words: &str) -> bool {
    has_text(drawn, words)
        && drawn.iter().any(|element| {
            !element.exiting
                && element.role == "dialog"
                && element
                    .label
                    .as_deref()
                    .is_some_and(|label| label.ends_with(words))
        })
}

/// Whether `words` are drawn anywhere among `drawn`.
fn has_text(drawn: &[ElementInfo], words: &str) -> bool {
    drawn.iter().any(|element| {
        !element.exiting
            && element
                .text
                .as_deref()
                .is_some_and(|text| text.contains(words))
    })
}

/// Whether the control `key` is drawn and can be pressed.
fn can_press(drawn: &[ElementInfo], key: &str) -> bool {
    drawn
        .iter()
        .any(|element| !element.exiting && element.key.as_deref() == Some(key) && element.focusable)
}

fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    can_press(&rt.elements(), key)
}

/// Whether a card offers nothing to press that answers the proposal or
/// changes it.
fn card_inert(drawn: &[ElementInfo]) -> bool {
    [
        card::HIRE,
        card::DECLINE,
        card::CHANGE,
        card::CHANGES,
        card::RETRY,
        card::SEND_DECLINE,
    ]
    .iter()
    .all(|key| !can_press(drawn, key))
}

/// The hire form the first window shows, when it shows one.
fn changed_form(rt: &Runtime<App>) -> Option<&form::Opened> {
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Hire(opened)) => Some(opened),
        _ => None,
    }
}

/// The line under a paired card's title: the computer, then the age.
fn subtitle(rt: &Runtime<App>) -> String {
    rt.elements()
        .into_iter()
        .filter(|element| !element.exiting)
        .filter_map(|element| element.text)
        .find(|text| text.starts_with("Shed \u{b7} "))
        .expect("the card's line naming Shed")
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

/// Opens a second window from the first, as Cmd+N or Ctrl+N does, and
/// returns its key.
fn second_window(w: &mut Paired) -> String {
    crate::windows::let_tests_open_windows();
    w.rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut w.rt, 2);
    let keys = w.rt.shared_window_keys();
    assert_eq!(keys.len(), 1, "one more window opened: {keys:?}");
    keys[0].to_owned()
}

/// Two windows over the design sample, the focused Alfonso on Workshop and
/// Shed listing its proposal.
struct Filed {
    w: Paired,
    /// Shed as the window first reached it.
    shed: Arc<Recorder>,
    /// Shed as the window reaches it now, once a new link replaced the first.
    shed_now: Arc<Recorder>,
    workshop: Arc<Recorder>,
    local: Local,
    id: String,
    /// Shed's list as it first served it.
    list: Value,
    /// The second window's key.
    b: String,
    /// How many calls this computer and Workshop had been asked before the
    /// proposal was listed: the windows' own reads, not the proposal's.
    here_from: usize,
    workshop_from: usize,
}

/// Shed lists a proposal of `decision`; a second window is open beside the
/// first.
fn filed(decision: Value) -> Filed {
    let list = listing(decision);
    let id = ids(&list)[0].clone();
    let (mut w, workshop, shed) = with_shed(&nothing_listed(), &list, hiring_computer());
    answers_as_shed(&shed);
    let local = Local::default();
    let calls = local.clone();
    let answered = persisted(&w.agent);
    w.rt.update(move |s, _| {
        s.data.computers.inventory = Some(named("Shed"));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            this_computer(&calls, &answered, op, params)
        }));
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
    let b = second_window(&mut w);
    let (here_from, workshop_from) = (w.here.asked().len(), workshop.asked().len());
    Filed {
        w,
        shed_now: shed.clone(),
        shed,
        workshop,
        local,
        id,
        list,
        b,
        here_from,
        workshop_from,
    }
}

impl Filed {
    /// The first window's key, which a request to bring it forward names.
    fn main(&self) -> String {
        let windows = &self.w.rt.state.windows;
        windows.key(windows.first_id()).to_owned()
    }

    /// Opens the card in the first window, as a press on its row would,
    /// and waits until `ready` holds.
    fn open_card_until(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
        let id = self.id.clone();
        self.w.rt.update(move |s, _| {
            let first = s.windows.first_id();
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            assert!(crate::panes::ask_dialog::open(s, By::Itself(first), &id));
        });
        self.w.until(what, ready);
        self.w.idle();
    }

    /// Opens the card, and waits for Shed to answer the card's reads.
    fn open_card(&mut self) {
        let shed = self.shed.clone();
        self.open_card_until("the card, with Shed's answers to its reads", move |rt| {
            rect_of(rt, card::DECLINE).is_some()
                && shed.answered(Op::ProjectsEnumerate.name()) >= 1
                && shed.answered(Op::CoreAgentPersonaChoices.name()) >= 1
        });
    }

    /// Closes what the first window shows and opens the card again, a new
    /// opening of the proposal, waiting until `ready` holds.
    fn reopen_card(&mut self, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
        self.w.rt.update(|s, _| {
            let first = s.windows.first_id();
            while s.windows.get(first).dialog.is_some() {
                s.close_dialog(first);
            }
        });
        self.pause();
        self.open_card_until(what, ready);
    }

    /// A second on the window's clock, so the next press isn't taken as the
    /// second click of a double click. The recorders' own frames advance no
    /// time.
    fn pause(&mut self) {
        for _ in 0..20 {
            self.w.rt.frame(0.05);
        }
    }

    /// Change first, by pointer, and waits until the form can hire.
    fn change_first(&mut self) {
        approvals::hit(&mut self.w, card::CHANGE, 0.);
        self.w.until("the changed form, able to hire", |rt| {
            enabled(rt, form::HIRE)
        });
        self.w.idle();
    }

    /// The form's Hire, by pointer.
    fn press_hire(&mut self) {
        approvals::hit(&mut self.w, form::HIRE, 0.);
    }

    /// The form's Hire, its hire then held on its way at Shed. Sending on
    /// what this returns lets Shed's receipt through.
    fn hire_held(&mut self) -> tokio::sync::oneshot::Sender<()> {
        let resume = self.shed.pause_reply(Op::CoreAgentHire.name());
        self.press_hire();
        let shed = self.shed.clone();
        self.w.until("the hire on its way to Shed", move |rt| {
            drawn(rt, MAKING) && count(&shed, Op::CoreAgentHire) == 1
        });
        self.w.idle();
        resume
    }

    /// Holds the pointer down in the middle of `key` and draws a frame.
    /// Returns where it holds.
    fn hold_down(&mut self, key: &str) -> (f32, f32) {
        let [x, y, width, height] =
            rect_of(&self.w.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
        let (x, y) = (x + width / 2., y + height / 2.);
        self.w.rt.pointer_move(x, y);
        self.w.rt.pointer_down(x, y);
        self.w.rt.frame(0.);
        (x, y)
    }

    /// Lets go of the pointer held down at `at`, and draws a while.
    fn let_go(&mut self, (x, y): (f32, f32)) {
        self.w.rt.pointer_up(x, y);
        self.w.idle();
    }

    /// Asks for the proposal by a press in the second window, the system
    /// answering a request to bring a window forward with `raise`. Returns
    /// the keys of the windows the press asked to bring forward.
    fn open_in_b(&mut self, raise: Activation) -> Vec<String> {
        answer_raises(raise);
        take_raised();
        let id = self.id.clone();
        in_window(&mut self.w.rt, &self.b, move |s, tx| {
            assert!(crate::panes::ask_dialog::open(s, By::Press(tx), &id));
        });
        take_raised()
    }

    /// What the second window draws once it has settled.
    fn b(&mut self) -> Vec<ElementInfo> {
        self.w
            .rt
            .with_window(&self.b, |window| {
                settle(window, 3);
                window.elements()
            })
            .expect("the second window is open")
    }

    /// The dialog the second window shows, when it shows one.
    fn b_dialog(&self) -> Option<&Dialog> {
        self.w
            .rt
            .state
            .windows
            .get(Some(self.b.as_str()))
            .dialog
            .as_ref()
    }

    /// Draws both windows until `ready` holds of what the second draws, for
    /// at most ten seconds: the reads run on the connection's own threads.
    fn until_b(&mut self, what: &str, ready: impl Fn(&[ElementInfo]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            self.w.rt.frame(0.);
            if ready(&self.b()) {
                return;
            }
            assert!(Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// A press on `key` in the second window, and frames there after it.
    fn press_in_b(&mut self, key: &str) {
        let key = key.to_owned();
        self.w
            .rt
            .with_window(&self.b, move |window| {
                let rect = rect_of(window, &key)
                    .unwrap_or_else(|| panic!("{key} is drawn in the second window"));
                click(window, rect);
                settle(window, 3);
            })
            .expect("the second window is open");
    }

    /// Lets presses act in the second window, as if it had waited out its
    /// input gate.
    fn settle_b_gate(&mut self) {
        in_window(&mut self.w.rt, &self.b, |s, tx| {
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        });
    }

    /// Each computer in `lists` lists the asks given beside it, in full, at
    /// once: on the recorder that answers for it, and as a full read of its
    /// list brings them into the window. Nothing is drawn yet.
    fn relist(&mut self, lists: &[(&'static str, &Value)]) {
        let mut reads = Vec::new();
        for &(computer, list) in lists {
            let on = if computer == SHED {
                &self.shed_now
            } else {
                &self.workshop
            };
            on.replace_reply_when("ask.list_pending_for_user", json!({}), &bytes(list));
            let (rows, _) = asks::pending(&bytes(list)).expect("a list of asks");
            reads.push((computer, rows));
        }
        self.w.rt.update(move |s, _| {
            for (computer, rows) in reads {
                s.data
                    .asks
                    .apply_there(computer, Update::All { rows, at: None });
                card::full_listing(&mut s.data, Some(computer));
            }
        });
    }

    /// Gives the window `shed` as Shed's link, or none once its link has
    /// gone; Workshop keeps its own.
    fn link_shed(&mut self, shed: Option<Arc<Recorder>>) {
        if let Some(shed) = &shed {
            self.shed_now = shed.clone();
        }
        let workshop = self.workshop.clone();
        self.w.rt.update(move |s, _| {
            s.data.links.stand_in(
                &[(WORKSHOP, WORKSHOP_BOX), (SHED, SHED_BOX)],
                [
                    (WORKSHOP.to_owned(), Some(workshop.link())),
                    (SHED.to_owned(), shed.map(|shed| shed.link())),
                ],
            );
        });
    }

    /// A press on the form's Hire while it can't hire, by pointer and by
    /// the hire chord: nothing is asked of Shed, not even the read before
    /// a hire.
    fn hire_is_off(&mut self) {
        assert!(rect_of(&self.w.rt, form::HIRE).is_some(), "Hire is drawn");
        assert!(!enabled(&self.w.rt, form::HIRE), "Hire can't be pressed");
        let before = self.shed_now.asked().len();
        approvals::hit(&mut self.w, form::HIRE, 0.);
        self.w.rt.key(chord());
        self.w.idle();
        let asked = proposal_calls(&self.shed_now, before);
        assert!(asked.is_empty(), "a press on Hire asked {asked:?}");
    }

    /// Draws the first window for a good while and checks that Shed was
    /// asked nothing of the proposal's while it rested.
    fn rests(&mut self) {
        let shed = [self.shed.clone(), self.shed_now.clone()];
        let before = shed.clone().map(|on| on.asked().len());
        for _ in 0..4 {
            self.w.idle();
        }
        for (on, from) in shed.iter().zip(before) {
            let asked = proposal_calls(on, from);
            assert!(asked.is_empty(), "asked while resting: {asked:?}");
        }
    }

    /// Checks that no computer was asked to answer the proposal.
    fn no_answers(&self) {
        for (name, on) in [
            ("Shed", &self.shed),
            ("Shed's new link", &self.shed_now),
            ("Workshop", &self.workshop),
            ("this computer", &self.w.here),
        ] {
            assert!(
                sent(on, Op::CoreAskAnswer).is_empty(),
                "{name} was asked to answer"
            );
        }
        assert!(
            !self
                .local
                .borrow()
                .iter()
                .any(|(op, _)| *op == Op::CoreAskAnswer)
        );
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
        assert!(local.is_empty(), "this computer's own calls: {local:?}");
        for (name, on, from) in [
            ("this computer", &self.w.here, self.here_from),
            ("Workshop", &self.workshop, self.workshop_from),
        ] {
            let asked = proposal_calls(on, from);
            assert!(asked.is_empty(), "{name} was asked {asked:?}");
        }
    }
}

/// The card in the first window, changed first: the second window asking
/// for the same proposal brings the first forward and opens nothing of its
/// own, and nothing is answered or read for it.
#[test]
fn a_second_window_brings_forward_the_form_changing_the_proposal_and_opens_nothing() {
    let mut f = filed(project_decision());
    f.open_card();
    f.change_first();
    let before = reads(&f.shed);
    let raised = f.open_in_b(Activation::Activated);
    assert_eq!(raised, [f.main()], "the second window asked for the first");
    assert!(f.b_dialog().is_none(), "the second window opened nothing");
    let watched = f.b();
    assert!(!can_press(&watched, card::HIRE) && !can_press(&watched, form::HIRE));
    let form = changed_form(&f.w.rt).expect("the first window keeps the changed form");
    assert!(form.is_paired());
    f.rests();
    assert_eq!(
        reads(&f.shed),
        before,
        "nothing was read for the second window"
    );
    assert!(changes(&f.shed).is_empty());
    f.no_answers();
    f.nothing_elsewhere();
}

/// The first window checks Shed's folders before its hire, or waits on the
/// hire itself, and can't be brought forward: the second window shows the
/// proposal only to watch, with nothing to press. The first window keeps
/// its press and gets the receipt; the second gets neither.
#[test]
fn a_second_window_that_cannot_bring_the_first_forward_only_watches_its_check_or_hire() {
    for making in [false, true] {
        let case = if making { "on Making" } else { "checking" };
        let mut f = filed(project_decision());
        f.open_card();
        f.change_first();
        let resume = if making {
            Some(f.hire_held())
        } else {
            f.shed.hold();
            f.press_hire();
            f.w.until("the last read of Shed's folders", |rt| drawn(rt, CHECKING));
            None
        };
        crate::gate::take_authorized();
        let raised = f.open_in_b(Activation::Unsupported);
        assert_eq!(raised, [f.main()], "{case}: asked for the first window");
        assert!(changed_form(&f.w.rt).is_some(), "{case}: the form stayed");
        assert!(matches!(f.b_dialog(), Some(Dialog::Ask(_))), "{case}");
        let watched = f.b();
        assert!(says(&watched, WAITING), "{case}");
        assert!(card_inert(&watched), "{case}");
        match resume {
            Some(resume) => {
                let _ = resume.send(());
            }
            None => f.shed.answer(),
        }
        f.w.until("the receipt in the first window", |rt| drawn(rt, HIRED));
        f.rests();
        assert_eq!(
            crate::gate::take_authorized().len(),
            usize::from(!making),
            "{case}: only the first window's press was spent, once"
        );
        assert!(matches!(f.b_dialog(), Some(Dialog::Ask(_))), "{case}");
        let watched = f.b();
        assert!(!has_text(&watched, HIRED), "{case}: the receipt moved");
        assert!(card_inert(&watched), "{case}");
        assert_eq!(
            reads(&f.shed),
            Reads {
                folders: 3,
                personas: 2,
                models: 1,
                previews: 2
            },
            "{case}: the second window read nothing"
        );
        assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()], "{case}");
        f.no_answers();
        f.nothing_elsewhere();
    }
}

/// The page for a copy Subconscious doesn't recognise comes up while Hire
/// waits for its last read of Shed's folders, and leaves before that read
/// answers. The press hires nobody. Hire can be pressed again at once, before
/// the old answer is in: that answer neither uses nor ends the new press,
/// whose own read hires once.
#[test]
fn a_hire_the_page_dropped_hires_nobody_and_leaves_a_later_press_alone() {
    use alfonso_core::wire::{Link, recognition::Recovery};
    for press_again in [false, true] {
        let mut f = filed(project_decision());
        f.open_card();
        f.change_first();
        let old = f.shed.pause_reply(Op::ProjectsEnumerate.name());
        f.press_hire();
        f.w.until("the last read of Shed's folders", |rt| drawn(rt, CHECKING));
        crate::gate::take_authorized();
        let link = f.w.rt.state.data.link.clone();
        f.w.rt
            .update(|s, _| *s.data.link = Link::Recovery(Recovery::Installed));
        f.w.idle();
        assert!(changed_form(&f.w.rt).is_some(), "the hidden form is gone");
        f.w.rt.update(move |s, _| *s.data.link = link);
        f.w.rt.frame(0.);
        f.w.rt.frame(0.);
        assert!(
            enabled(&f.w.rt, form::HIRE),
            "the dropped press still waits for its read"
        );

        let folders = count(&f.shed, Op::ProjectsEnumerate);
        let own = press_again.then(|| {
            let own = f.shed.pause_reply(Op::ProjectsEnumerate.name());
            f.pause();
            f.press_hire();
            let shed = f.shed.clone();
            f.w.until("the new press's read", move |rt| {
                drawn(rt, CHECKING) && count(&shed, Op::ProjectsEnumerate) == folders + 1
            });
            own
        });
        old.send(()).unwrap();
        for _ in 0..4 {
            f.w.idle();
        }
        assert!(changes(&f.shed).is_empty(), "the old answer hired");
        assert!(crate::gate::take_authorized().is_empty());
        if let Some(own) = own {
            assert!(drawn(&f.w.rt, CHECKING), "the old answer ended the press");
            own.send(()).unwrap();
            f.w.until("the hire", |rt| drawn(rt, HIRED));
            f.w.idle();
            assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
            assert_eq!(crate::gate::take_authorized().len(), 1);
        }
        f.no_answers();
        f.nothing_elsewhere();
    }
}

/// This computer files a proposal under the very id of the one Shed filed.
/// While the first window waits on Shed's hire, the second opens this
/// computer's proposal at once, bringing nothing forward, and declines it
/// here. Shed's receipt reaches only the first window.
#[test]
fn the_same_ask_id_from_two_computers_opens_in_each_window_without_crossing() {
    let mut f = filed(project_decision());
    f.open_card();
    f.change_first();
    let resume = f.hire_held();
    let mut decision = project_decision();
    decision["name"] = json!("here-triage");
    decision["tag"] = json!("here-triage");
    let (mut rows, _) = asks::pending(&bytes(&listing(decision))).expect("this computer's list");
    f.w.rt.update(move |s, _| {
        let agent = s.windows.first().focus.to_string();
        for row in &mut rows {
            row.ask.agent.clone_from(&agent);
            row.head_agent = Some(agent.clone());
        }
        s.data.asks.apply(Update::All { rows, at: None });
        card::full_listing(&mut s.data, None);
    });
    let id = f.id.clone();
    f.w.until("this computer's proposal under the same id", move |rt| {
        rt.state.data.asks.computer_of(&id) == Some(None)
    });
    let raised = f.open_in_b(Activation::Activated);
    assert!(
        raised.is_empty(),
        "another computer's proposal raised a window"
    );
    let held = match f.b_dialog() {
        Some(Dialog::Ask(opened)) => opened.held_key(),
        _ => None,
    };
    assert_eq!(
        held,
        Some(AskKey {
            issuer: None,
            id: f.id.clone()
        })
    );
    assert!(
        changed_form(&f.w.rt).is_some(),
        "the first window keeps Shed's"
    );
    f.settle_b_gate();
    f.until_b("this computer's card, open to answer", |b| {
        can_press(b, card::DECLINE) && has_text(b, "Hire here-triage")
    });
    f.press_in_b(card::DECLINE);
    f.until_b("the reply field's Decline", |b| {
        can_press(b, card::SEND_DECLINE)
    });
    f.press_in_b(card::SEND_DECLINE);
    let local = f.local.clone();
    f.until_b("the decline here", move |_| {
        local
            .borrow()
            .iter()
            .any(|(op, _)| *op == Op::CoreAskAnswer)
    });
    let _ = resume.send(());
    f.w.until("Shed's receipt in the first window", |rt| drawn(rt, HIRED));
    f.rests();
    assert!(
        !has_text(&f.b(), HIRED),
        "Shed's receipt reached the second"
    );
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    let here: Vec<(Op, Value)> = f
        .local
        .borrow()
        .iter()
        .filter(|(op, _)| matches!(op, Op::CoreAskAnswer | Op::CoreAgentHire))
        .cloned()
        .collect();
    assert_eq!(here.len(), 1, "{here:?}");
    assert_eq!(here[0].0, Op::CoreAskAnswer);
    assert_eq!(here[0].1["requestID"], json!(f.id));
    assert_eq!(here[0].1["answer"], "Decline");
    assert!(f.w.here.asked().iter().all(|asked| !asked.write));
    let asked = proposal_calls(&f.workshop, f.workshop_from);
    assert!(asked.is_empty(), "Workshop was asked {asked:?}");
}

/// How Shed's link changes under an open proposal.
#[derive(Clone, Copy, Debug)]
enum LinkChange {
    /// The link goes.
    Lost,
    /// A new link to Shed takes its place.
    Replaced,
    /// The link goes and Shed is paired again on the same fingerprint, its
    /// list then holding the very same proposal.
    PairedAgain,
}

/// Whichever way Shed's link changes, the card and the changed form ask
/// for a new review, in words and in their spoken label, and send nothing.
#[test]
fn a_lost_replaced_or_repaired_link_asks_for_a_new_review_and_sends_nothing() {
    for change in [
        LinkChange::Lost,
        LinkChange::Replaced,
        LinkChange::PairedAgain,
    ] {
        for changing in [false, true] {
            let opened = if changing {
                "the changed form"
            } else {
                "the card"
            };
            let case = format!("{change:?}, {opened}");
            let mut f = filed(project_decision());
            f.open_card();
            if changing {
                f.change_first();
            }
            let other = shed_again(&f.list);
            let shed_from = f.shed.asked().len();
            let was = binding(&f.w.rt, SHED).expect("Shed's link");
            match change {
                LinkChange::Lost => f.link_shed(None),
                LinkChange::Replaced => {
                    f.link_shed(Some(other.clone()));
                    f.w.until("the new link", move |rt| {
                        binding(rt, SHED).is_some_and(|now| now != was)
                    });
                }
                LinkChange::PairedAgain => {
                    let shed = f.shed.clone();
                    let lists = shed.answered("ask.list_pending_for_user");
                    f.link_shed(None);
                    f.w.until("Shed's link gone", |rt| binding(rt, SHED).is_none());
                    f.link_shed(Some(shed.clone()));
                    f.w.until("Shed paired again, listing the proposal again", move |rt| {
                        binding(rt, SHED).is_some_and(|now| now != was)
                            && shed.answered("ask.list_pending_for_user") > lists
                    });
                }
            }
            f.w.until(&format!("{case}: a new review asked for"), |rt| {
                says(&rt.elements(), REOPEN)
            });
            f.w.idle();
            assert!(says(&f.w.rt.elements(), REOPEN), "{case}");
            if changing {
                f.hire_is_off();
            } else {
                assert!(card_inert(&f.w.rt.elements()), "{case}");
            }
            f.rests();
            for (name, on, from) in [("Shed", &f.shed, shed_from), ("the new link", &other, 0)] {
                assert!(changes(on).is_empty(), "{case}: {name} was asked to change");
                let asked = proposal_calls(on, from);
                assert!(asked.is_empty(), "{case}: {name} was asked {asked:?}");
            }
            f.no_answers();
            f.nothing_elsewhere();
        }
    }
}

/// How an open proposal goes from Shed's list.
#[derive(Clone, Copy, Debug)]
enum Gone {
    /// Shed withdraws it and no other computer lists it.
    Withdrawn,
    /// Shed's link goes; the list it last sent is kept.
    LinkLost,
    /// Shed withdraws it while Workshop lists the same id.
    ListedElsewhere,
}

/// Withdrawn, the proposal is closed. A lost link, or the same id listed
/// by another computer, asks for a new review instead. Each is said in
/// words and in the spoken label of the card and of the changed form, and
/// nothing is sent.
#[test]
fn withdrawal_link_loss_and_the_same_id_listed_elsewhere_each_say_their_own_sentence() {
    for (gone, sentence) in [
        (Gone::Withdrawn, CLOSED),
        (Gone::LinkLost, REOPEN),
        (Gone::ListedElsewhere, REOPEN),
    ] {
        for changing in [false, true] {
            let opened = if changing {
                "the changed form"
            } else {
                "the card"
            };
            let case = format!("{gone:?}, {opened}");
            let mut f = filed(project_decision());
            f.open_card();
            if changing {
                f.change_first();
            }
            let none = nothing_listed();
            match gone {
                Gone::Withdrawn => f.relist(&[(SHED, &none)]),
                Gone::LinkLost => f.link_shed(None),
                Gone::ListedElsewhere => {
                    let list = f.list.clone();
                    f.relist(&[(SHED, &none), (WORKSHOP, &list)]);
                }
            }
            f.w.until(&format!("{case}: {sentence}"), |rt| {
                says(&rt.elements(), sentence)
            });
            f.w.idle();
            let drawn = f.w.rt.elements();
            assert!(says(&drawn, sentence), "{case}");
            let other = if sentence == CLOSED { REOPEN } else { CLOSED };
            assert!(!has_text(&drawn, other), "{case}: {other}");
            if changing {
                f.hire_is_off();
            } else {
                assert!(card_inert(&drawn), "{case}");
            }
            f.rests();
            assert!(changes(&f.shed).is_empty(), "{case}");
            f.no_answers();
            f.nothing_elsewhere();
        }
    }
}

/// Approve refused because the proposal is closed, while Shed still lists
/// it: the decision retires, and a new opening of it stays closed.
/// Refused because it was revised: the card asks for a new review, and once
/// Shed lists the revision, that revision is reviewed and answered afresh.
#[test]
fn a_closed_or_revised_refusal_retires_or_reopens() {
    let mut f = filed(project_decision());
    f.shed.replace_with_refusal(
        Op::CoreAskAnswer.name(),
        json!({}),
        br#"{"code":"proposal_not_open","message":"The proposal is no longer open."}"#,
    );
    f.open_card();
    approvals::hit(&mut f.w, card::HIRE, 0.);
    f.w.until("the closed refusal", |rt| says(&rt.elements(), CLOSED));
    assert!(
        f.w.rt
            .state
            .data
            .asks
            .listed_on(Some(SHED), &f.id)
            .is_some(),
        "Shed still lists the proposal"
    );
    assert!(card_inert(&f.w.rt.elements()));
    f.reopen_card("the card opened again, closed", |rt| {
        says(&rt.elements(), CLOSED)
    });
    assert!(card_inert(&f.w.rt.elements()));
    f.rests();
    assert_eq!(changes(&f.shed), [Op::CoreAskAnswer.name()]);
    f.nothing_elsewhere();

    let mut f = filed(project_decision());
    f.shed.replace_with_refusal(
        Op::CoreAskAnswer.name(),
        json!({}),
        br#"{"code":"ask_revised","message":"The proposal changed."}"#,
    );
    f.open_card();
    approvals::hit(&mut f.w, card::HIRE, 0.);
    f.w.until("the revised refusal", |rt| says(&rt.elements(), REOPEN));
    assert!(
        f.w.rt
            .state
            .data
            .asks
            .listed_on(Some(SHED), &f.id)
            .is_some()
    );
    assert!(card_inert(&f.w.rt.elements()));
    let revision = revised(&f.list, "revised-triage");
    f.shed
        .replace_reply_when(Op::CoreAskAnswer.name(), json!({}), &persisted(&f.w.agent));
    f.relist(&[(SHED, &revision)]);
    f.reopen_card("the revision, open to answer", |rt| {
        enabled(rt, card::HIRE) && drawn(rt, "Hire revised-triage")
    });
    approvals::hit(&mut f.w, card::HIRE, 0.);
    let shed = f.shed.clone();
    f.w.until("the revision's approval and its outcome read", move |_| {
        sent(&shed, Op::CoreAskAnswer).len() == 2 && count(&shed, Op::CoreAskGet) == 1
    });
    f.rests();
    let answers = sent(&f.shed, Op::CoreAskAnswer);
    assert_eq!(answers[0]["expectedRevision"], 1);
    assert_eq!(answers[1]["expectedRevision"], 2);
    for answer in &answers {
        assert_eq!(answer["requestID"], json!(f.id));
        assert_eq!(answer["answer"], "Approve");
    }
    f.nothing_elsewhere();
}

/// A reply that can't be read: the answer may have arrived or not. The card
/// opened again takes it over and offers Try again as the first one did,
/// also over a new link that lists the proposal unchanged. Opening it sends
/// nothing, and Try again sends the very same answer.
#[test]
fn a_card_opened_again_takes_over_an_unconfirmed_answer_and_tries_it_again() {
    for (way, relinked) in [
        (card::HIRE, false),
        (card::HIRE, true),
        (card::DECLINE, false),
    ] {
        let case = format!("{way}, a new link: {relinked}");
        let mut f = filed(project_decision());
        f.shed
            .replace_reply_when(Op::CoreAskAnswer.name(), json!({}), UNREADABLE);
        f.open_card();
        approvals::hit(&mut f.w, way, 0.);
        if way == card::DECLINE {
            f.w.until("the reply field", |rt| enabled(rt, card::SEND_DECLINE));
            f.pause();
            approvals::hit(&mut f.w, card::SEND_DECLINE, 0.);
        }
        f.w.until("Try again on the card", |rt| enabled(rt, card::RETRY));
        if relinked {
            let was = binding(&f.w.rt, SHED).expect("Shed's link");
            let list = f.list.clone();
            f.link_shed(Some(shed_again(&list)));
            let id = f.id.clone();
            f.w.until("the proposal listed over the new link", move |rt| {
                let data = &rt.state.data;
                binding(rt, SHED).is_some_and(|now| now != was)
                    && data.proposal_operations.listed_on(&data.ask_at(&id).place)
                    && data.asks.known_on(Some(SHED))
            });
        }
        f.reopen_card("Try again on the card opened again", |rt| {
            enabled(rt, card::RETRY)
        });
        let drawn = f.w.rt.elements();
        assert!(!says(&drawn, UNCONFIRMED), "{case}");
        for key in [card::HIRE, card::DECLINE, card::CHANGE, card::SEND_DECLINE] {
            assert!(!can_press(&drawn, key), "{case}: {key}");
        }
        f.rests();
        let before = sent(&f.shed, Op::CoreAskAnswer);
        assert_eq!(before.len(), 1, "{case}: opening it sent nothing");

        let shed = f.shed_now.clone();
        shed.replace_reply_when(Op::CoreAskAnswer.name(), json!({}), &persisted(&f.w.agent));
        approvals::hit(&mut f.w, card::RETRY, 0.);
        let to = shed.clone();
        let answers = if relinked { 1 } else { 2 };
        f.w.until("the answer sent again", move |_| {
            sent(&to, Op::CoreAskAnswer).len() == answers
        });
        f.rests();
        assert_eq!(
            sent(&shed, Op::CoreAskAnswer).last(),
            before.last(),
            "{case}: the very same answer"
        );
        assert!(!enabled(&f.w.rt, card::RETRY), "{case}: taken");
        f.nothing_elsewhere();
    }
}

/// Two decisions that read the same, since neither placement can be read,
/// but that Shed serves with different `reports_to`. Hire held down on the
/// first while Shed replaces it with the second sends nothing, and neither
/// does a later click where Hire was.
#[test]
fn a_held_approval_sends_nothing_once_only_an_unreadable_placement_changes() {
    let mut f = filed(unreadable_placement("agent_00000005"));
    let mut replacement = f.list.clone();
    replacement["result"][0]["hireDecision"] = unreadable_placement("agent_00000006");
    let (old, _) = asks::pending(&bytes(&f.list)).expect("the proposal");
    let (new, _) = asks::pending(&bytes(&replacement)).expect("its replacement");
    assert!(
        matches!(
            &old[0].ask.hire,
            Some(alfonso_core::wire::hire::Decision::Hire(proposed)) if proposed.placement.is_none()
        ),
        "neither placement can be read"
    );
    assert_eq!(
        old[0].ask.hire, new[0].ask.hire,
        "the decisions read the same"
    );
    assert_ne!(old[0].hire_decision, new[0].hire_decision);
    f.open_card();
    assert!(
        rect_of(&f.w.rt, card::CHANGE).is_none(),
        "an unreadable placement can't be changed first"
    );
    let hire = rect_of(&f.w.rt, card::HIRE).expect("the card's Hire");
    let held = f.hold_down(card::HIRE);
    f.relist(&[(SHED, &replacement)]);
    f.w.idle();
    f.let_go(held);
    let drawn = f.w.rt.elements();
    assert!(says(&drawn, REOPEN));
    assert!(card_inert(&drawn));
    click(&mut f.w.rt, hire);
    f.w.idle();
    f.rests();
    f.no_answers();
    f.nothing_elsewhere();
}

/// Hire held down while the purpose is changed from the keyboard sends no
/// hire, nor the read before one; the changed purpose then needs its own
/// press. During the read before a hire, Shed's computer renamed in the
/// computer list, or the proposal revised on Shed, stops the hire. So does
/// Return on a Hire that holds the keyboard once Shed revised the proposal.
#[test]
fn a_material_change_during_a_held_press_or_the_last_check_sends_no_hire() {
    let mut f = filed(project_decision());
    f.w.rt.window_focus(true);
    f.open_card();
    f.change_first();
    let held = f.hold_down(form::HIRE);
    tab_to(&mut f.w, form::PURPOSE);
    f.w.rt.key(KeyEvent::from(Key::Text("!".into())));
    f.w.idle();
    let purpose = changed_form(&f.w.rt)
        .expect("the changed form")
        .purpose_text()
        .to_owned();
    assert_ne!(purpose, PURPOSE, "the purpose changed while Hire was held");
    f.let_go(held);
    f.rests();
    assert_eq!(reads(&f.shed).folders, 2, "not even the read before a hire");
    assert!(changes(&f.shed).is_empty());
    f.pause();
    f.press_hire();
    let shed = f.shed.clone();
    f.w.until("the hire at Shed", move |_| {
        !sent(&shed, Op::CoreAgentHire).is_empty()
    });
    f.rests();
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["purpose"], json!(purpose));
    f.nothing_elsewhere();

    for renamed in [true, false] {
        let case = if renamed {
            "Shed renamed"
        } else {
            "the proposal revised"
        };
        let mut f = filed(project_decision());
        f.open_card();
        f.change_first();
        f.shed.hold();
        f.press_hire();
        f.w.until("the last read of Shed's folders", |rt| drawn(rt, CHECKING));
        if renamed {
            f.w.rt
                .update(|s, _| s.data.computers.inventory = Some(named("Barn")));
        } else {
            let revision = revised(&f.list, "revised-triage");
            f.relist(&[(SHED, &revision)]);
        }
        f.w.until(&format!("{case}: a new review asked for"), |rt| {
            says(&rt.elements(), REOPEN)
        });
        f.shed.answer();
        let shed = f.shed.clone();
        f.w.until("the late read of Shed's folders", move |_| {
            shed.answered(Op::ProjectsEnumerate.name()) == 3
        });
        f.rests();
        assert!(sent(&f.shed, Op::CoreAgentHire).is_empty(), "{case}");
        assert!(changes(&f.shed).is_empty(), "{case}");
        f.hire_is_off();
        f.nothing_elsewhere();
    }

    let mut f = filed(project_decision());
    f.w.rt.window_focus(true);
    f.open_card();
    f.change_first();
    tab_to(&mut f.w, form::HIRE);
    // Shed revises the proposal, and Return comes before the window draws
    // again.
    let revision = revised(&f.list, "revised-triage");
    f.relist(&[(SHED, &revision)]);
    f.w.rt.key(KeyEvent::from(Key::Enter));
    f.w.idle();
    assert!(says(&f.w.rt.elements(), REOPEN));
    f.w.rt.key(KeyEvent::from(Key::Enter));
    f.w.rt.key(chord());
    f.w.idle();
    f.rests();
    assert_eq!(reads(&f.shed).folders, 2, "not even the read before a hire");
    assert!(changes(&f.shed).is_empty());
    f.nothing_elsewhere();
}

/// A feed arrival can rebuild the model with the app clock. Set both to the
/// same instant and force an unrelated arrival so the test doesn't depend
/// on when the paired computers finish answering the card's reads.
fn show_time(f: &mut Filed, now: i64, modules: usize) {
    f.w.rt.update(move |s, _| {
        s.test_clock = Some(Rc::new(Cell::new(now)));
        s.model.now = now;
    });
    f.w.rt
        .state
        .live
        .as_ref()
        .unwrap()
        .queue_for_test(move |data| {
            data.apply_link_answer(Link::Connected {
                modules,
                ready: modules,
            });
        });
    f.w.until("the link update at the chosen time", |rt| {
        *rt.state.arrival_clock == now
            && *rt.state.data.link
                == Link::Connected {
                    modules,
                    ready: modules,
                }
    });
    assert_eq!(f.w.rt.state.model.now, now);
}

/// A press held while only the time changes still goes, once: the card's
/// Hire while its age moves on, the form's Hire held across an hour, and
/// the form's hire while an hour passes during the read before it.
#[test]
fn an_age_that_changes_during_a_held_press_or_the_last_check_still_sends_once() {
    let mut f = filed(project_decision());
    f.open_card();
    let id = f.id.clone();
    let at =
        f.w.rt
            .state
            .model
            .asks
            .iter()
            .find(|ask| ask.id == id)
            .expect("the proposal's ask")
            .at;
    show_time(&mut f, at + 2 * 60_000, 5);
    let before = subtitle(&f.w.rt);
    let held = f.hold_down(card::HIRE);
    show_time(&mut f, at + 3 * 3_600_000, 6);
    assert_ne!(subtitle(&f.w.rt), before, "the card's age moved on");
    assert_eq!(before, "Shed · Approval · 2m ago");
    assert_eq!(subtitle(&f.w.rt), "Shed · Approval · 3h ago");
    assert!(changes(&f.shed).is_empty());
    f.let_go(held);
    let shed = f.shed.clone();
    f.w.until("the approval and its outcome read", move |_| {
        sent(&shed, Op::CoreAskAnswer).len() == 1 && count(&shed, Op::CoreAskGet) == 1
    });
    f.rests();
    assert_eq!(changes(&f.shed), [Op::CoreAskAnswer.name()]);
    f.nothing_elsewhere();

    for during_check in [false, true] {
        let case = if during_check {
            "during the check"
        } else {
            "while held"
        };
        let mut f = filed(project_decision());
        f.open_card();
        f.change_first();
        let later = f.w.rt.state.model.now + 3_600_000;
        if during_check {
            f.shed.hold();
            f.press_hire();
            f.w.until("the last read of Shed's folders", |rt| drawn(rt, CHECKING));
            show_time(&mut f, later, 5);
            f.shed.answer();
        } else {
            let held = f.hold_down(form::HIRE);
            show_time(&mut f, later, 5);
            assert!(changes(&f.shed).is_empty());
            f.let_go(held);
        }
        f.w.until("the hire's receipt", |rt| drawn(rt, HIRED));
        f.rests();
        assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()], "{case}");
        assert_eq!(reads(&f.shed).folders, 3, "{case}");
        f.nothing_elsewhere();
    }
}

/// The creature picker open on the changed form when Shed's link goes:
/// its Use, still drawn and pressed, takes nothing and leaves the picker
/// open, and Esc or the picker's Cancel still closes it.
#[test]
fn the_avatar_picker_takes_nothing_once_the_proposal_needs_a_new_review() {
    const USE: &str = "hire-picker-use";
    for by_escape in [true, false] {
        let case = if by_escape { "Esc" } else { "Cancel" };
        let mut f = filed(project_decision());
        f.open_card();
        f.change_first();
        approvals::hit(&mut f.w, form::avatar::CHANGE, 0.);
        f.w.until("the creature picker", |rt| rect_of(rt, USE).is_some());
        for at in 0..8 {
            if enabled(&f.w.rt, USE) {
                break;
            }
            let tile = format!("hire-picker-type-{at}");
            if rect_of(&f.w.rt, &tile).is_some() {
                approvals::hit(&mut f.w, &tile, 0.);
            }
        }
        assert!(enabled(&f.w.rt, USE), "another creature is picked");
        f.link_shed(None);
        f.w.until("a new review asked for", |rt| says(&rt.elements(), REOPEN));
        // Use still draws as a control that takes presses: only its own
        // check, at the press, finds the review gone.
        assert!(enabled(&f.w.rt, USE), "{case}: Use can still be pressed");
        let use_it = rect_of(&f.w.rt, USE).expect("Use this avatar");
        click(&mut f.w.rt, use_it);
        f.w.idle();
        assert!(
            rect_of(&f.w.rt, USE).is_some(),
            "{case}: Use took the creature and closed the picker"
        );
        if by_escape {
            f.w.rt.key(KeyEvent::from(Key::Escape));
        } else {
            approvals::hit(&mut f.w, "hire-picker-cancel", 0.);
        }
        f.w.idle();
        assert!(rect_of(&f.w.rt, USE).is_none(), "{case} closes the picker");
        assert!(says(&f.w.rt.elements(), REOPEN), "{case}");
        f.hire_is_off();
        f.rests();
        assert!(changes(&f.shed).is_empty(), "{case}");
        f.nothing_elsewhere();
    }
}

/// A changed hire on its way while Shed's receipt and Shed's list both
/// wait: the second window, brought forward or not, never answers or hires,
/// and across both windows that is one `agent.hire` and no answer. The
/// first window shows the receipt, and keeps showing it once Shed's list
/// lets the proposal go.
#[test]
fn a_changed_hire_is_one_hire_and_no_answer_across_two_windows_while_its_receipt_and_list_wait() {
    let mut f = filed(project_decision());
    f.open_card();
    f.change_first();
    let resume = f.hire_held();
    let raised = f.open_in_b(Activation::Activated);
    assert_eq!(raised, [f.main()]);
    assert!(f.b_dialog().is_none(), "brought forward, nothing opens");
    let raised = f.open_in_b(Activation::Unsupported);
    assert_eq!(raised, [f.main()]);
    let watched = f.b();
    assert!(says(&watched, WAITING) && card_inert(&watched));
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    f.no_answers();
    let _ = resume.send(());
    f.w.until("the receipt in the first window", |rt| drawn(rt, HIRED));
    assert!(
        f.w.rt
            .state
            .data
            .asks
            .listed_on(Some(SHED), &f.id)
            .is_some(),
        "Shed's list hasn't caught up"
    );
    let watched = f.b();
    assert!(!has_text(&watched, HIRED) && card_inert(&watched));
    f.relist(&[(SHED, &nothing_listed())]);
    f.w.idle();
    assert!(drawn(&f.w.rt, HIRED), "the outcome stays in sight");
    f.rests();
    let hires = sent(&f.shed, Op::CoreAgentHire);
    assert_eq!(hires.len(), 1);
    assert_eq!(hires[0]["proposal"], json!(f.id));
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    f.no_answers();
    f.nothing_elsewhere();
}

/// The form closed while its read before the hire is still on its way:
/// the read's late answer hires nothing and spends no press, and the
/// proposal is free, so the second window opens it, able to answer.
#[test]
fn closing_the_form_before_its_last_read_answers_sends_nothing_and_frees_the_proposal() {
    let mut f = filed(project_decision());
    f.open_card();
    f.change_first();
    f.shed.hold();
    f.press_hire();
    f.w.until("the last read of Shed's folders", |rt| drawn(rt, CHECKING));
    approvals::hit(&mut f.w, form::CANCEL, 0.);
    f.w.until("the form closed", |rt| {
        rt.state.windows.first().dialog.is_none()
    });
    crate::gate::take_authorized();
    let raised = f.open_in_b(Activation::Activated);
    assert!(raised.is_empty(), "no window holds the proposal now");
    f.until_b("the card in the second window, open to answer", |b| {
        can_press(b, card::DECLINE) && can_press(b, card::HIRE)
    });
    f.shed.answer();
    let shed = f.shed.clone();
    f.until_b("the late reads", move |_| {
        shed.answered(Op::ProjectsEnumerate.name()) >= 4
    });
    f.rests();
    let watched = f.b();
    assert!(can_press(&watched, card::DECLINE) && can_press(&watched, card::HIRE));
    assert!(
        crate::gate::take_authorized().is_empty(),
        "the reserved press was spent"
    );
    assert!(changes(&f.shed).is_empty());
    f.no_answers();
    f.nothing_elsewhere();
}

/// The form closed once its hire went: the card opened again only waits,
/// Shed's late receipt goes to no new opening and settles the proposal,
/// and while Shed still lists it, it stays closed.
#[test]
fn a_receipt_after_the_form_closed_reaches_no_new_opening_and_settles_the_proposal() {
    let mut f = filed(project_decision());
    f.open_card();
    f.change_first();
    let resume = f.hire_held();
    approvals::hit(&mut f.w, form::CLOSE, 0.);
    f.w.until("the form closed", |rt| changed_form(rt).is_none());
    f.reopen_card("the card opened again, waiting", |rt| {
        says(&rt.elements(), WAITING)
    });
    assert!(card_inert(&f.w.rt.elements()));
    let _ = resume.send(());
    let shed = f.shed.clone();
    f.w.until("the late receipt settling the proposal", move |rt| {
        shed.answered(Op::CoreAgentHire.name()) == 1 && says(&rt.elements(), CLOSED)
    });
    assert!(!drawn(&f.w.rt, HIRED), "the receipt went to a new opening");
    assert!(card_inert(&f.w.rt.elements()));
    assert!(
        f.w.rt
            .state
            .data
            .asks
            .listed_on(Some(SHED), &f.id)
            .is_some()
    );
    f.reopen_card("the card opened once more, closed", |rt| {
        says(&rt.elements(), CLOSED)
    });
    assert!(card_inert(&f.w.rt.elements()));
    f.rests();
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    f.no_answers();
    f.nothing_elsewhere();
}

/// A changed hire whose reply can't be read may have arrived. The proposal's
/// card doesn't show what the person changed, so opened again it only
/// watches, with nothing to press and nothing sent again.
#[test]
fn an_unknown_changed_hire_leaves_a_new_opening_only_watching() {
    let mut f = filed(project_decision());
    f.shed
        .replace_reply_when(Op::CoreAgentHire.name(), json!({}), UNREADABLE);
    f.open_card();
    f.change_first();
    f.press_hire();
    f.w.until("the hire unconfirmed on Making", |rt| {
        drawn(rt, UNCONFIRMED)
    });
    approvals::hit(&mut f.w, form::CLOSE, 0.);
    f.w.until("the form closed", |rt| changed_form(rt).is_none());
    f.reopen_card("the card opened again, watching", |rt| {
        says(&rt.elements(), UNCONFIRMED)
    });
    assert!(card_inert(&f.w.rt.elements()));
    f.rests();
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    f.no_answers();
    f.nothing_elsewhere();
}

/// A changed hire on its way when a new link to Shed replaces the first and
/// lists a replacement under the same id. The second window can only watch
/// while the first holds the hire. The original receipt, arriving late over
/// the link it went on, completes the first window's Making page and never
/// the replacement. Only once both openings close and Shed's full list
/// holds the replacement can it be reviewed, still with nothing written
/// over the new link.
#[test]
fn a_late_receipt_never_reaches_a_replacement_with_the_same_id_on_a_new_link() {
    let mut f = filed(project_decision());
    f.open_card();
    f.change_first();
    let resume = f.hire_held();
    let replacement = revised(&f.list, "replacement-triage");
    let new_link = shed_again(&replacement);
    let was = binding(&f.w.rt, SHED).expect("Shed's link");
    f.link_shed(Some(new_link.clone()));
    let id = f.id.clone();
    f.w.until("the replacement listed over the new link", move |rt| {
        binding(rt, SHED).is_some_and(|now| now != was)
            && rt
                .state
                .data
                .asks
                .listed_on(Some(SHED), &id)
                .is_some_and(|row| row.revision == 2)
    });
    f.w.until("the first window asking for a new review", |rt| {
        says(&rt.elements(), REOPEN)
    });
    let raised = f.open_in_b(Activation::Unsupported);
    assert_eq!(raised, [f.main()]);
    let watched = f.b();
    assert!(says(&watched, WAITING) && card_inert(&watched));
    let _ = resume.send(());
    f.w.until("the late receipt on the first window's Making page", |rt| {
        drawn(rt, HIRED)
    });
    assert!(matches!(f.b_dialog(), Some(Dialog::Ask(_))));
    let watched = f.b();
    assert!(!has_text(&watched, HIRED) && card_inert(&watched));
    approvals::hit(&mut f.w, form::CLOSE, 0.);
    f.w.until("the first window's form closed", |rt| {
        changed_form(rt).is_none()
    });
    in_window(&mut f.w.rt, &f.b, |s, tx| s.close_dialog(tx.window_key()));
    f.relist(&[(SHED, &replacement)]);
    f.w.idle();
    let raised = f.open_in_b(Activation::Activated);
    assert!(raised.is_empty(), "no window holds the replacement");
    f.until_b("the replacement, open to answer", |b| {
        can_press(b, card::DECLINE) && has_text(b, "Hire replacement-triage")
    });
    f.rests();
    assert_eq!(changes(&f.shed), [Op::CoreAgentHire.name()]);
    assert_eq!(sent(&f.shed, Op::CoreAgentHire)[0]["name"], json!(NAME));
    assert!(changes(&new_link).is_empty(), "written over the new link");
    f.no_answers();
    f.nothing_elsewhere();
}
