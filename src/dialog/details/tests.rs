use std::{cell::RefCell, rc::Rc};

use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use rune::{ElementInfo, KeyEvent, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::screen_tests::{click, rect_of, settle, window_of};

#[cfg(tests_in = "details")]
mod browse;
#[cfg(tests_in = "details")]
mod computer;
#[cfg(tests_in = "details")]
mod flows;
#[cfg(tests_in = "details")]
mod folders;
#[cfg(tests_in = "details")]
mod harness;
#[cfg(tests_in = "details")]
mod harness_names;
#[cfg(tests_in = "details")]
mod hire;
#[cfg(tests_in = "details")]
mod history;
mod place;
#[cfg(tests_in = "details")]
mod rail;
#[cfg(tests_in = "details")]
mod remote_scenes;

pub(in crate::dialog) type Calls = Rc<RefCell<Vec<(Op, Value)>>>;

/// A window whose details open with pages at the left, ready to open them.
pub(in crate::dialog) fn window() -> (Runtime<App>, String, Calls) {
    window_sized((1400., 1000.))
}

pub(in crate::dialog) fn window_sized(size: (f32, f32)) -> (Runtime<App>, String, Calls) {
    let mut rt = window_of(size);
    let calls = Calls::default();
    let sent = calls.clone();
    rt.update(|s, _| {
        crate::context_rail(s, false);
        let id = crate::dialog::agent_scenes::agent(s, true);
        *s.windows.first_mut().focus = id.clone();
        let agent = s
            .model
            .agents
            .iter_mut()
            .find(|agent| agent.id == id)
            .unwrap();
        agent.project_id = Some("pj-atlas".into());
        agent.project = "Atlas".into();
        s.data.asks.pending.read = true;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.data.agent_dialogs.calls =
            Some(Box::new(move |op, params| default_reply(&sent, op, params)));
    });
    settle(&mut rt, 3);
    let id = rt.state.windows.first().focus.clone();
    crate::gate::take_authorized();
    (rt, id, calls)
}

pub(in crate::dialog) fn default_reply(
    calls: &Calls,
    op: Op,
    params: Value,
) -> Result<Vec<u8>, CallError> {
    if op == Op::CoreAgentSwitchStatusWatch {
        // The dialog follows its Alfonso's move to another harness while it
        // is open. These tests' Alfonso has none, and the calls they count
        // are the dialog's own reads and writes.
        return Ok(json!({"kind": "resync", "switch": null})
            .to_string()
            .into_bytes());
    }
    if op == Op::CoreAgentSwitchTargets {
        // The dialog reads where a move to another harness may go as it
        // opens. These tests' Prefrontal is older than that list, so the
        // app's own fixed rule stands, as it did before the list; the
        // Harness row's own tests answer it. Like the watch above, it isn't
        // among the calls these tests count.
        return Err(scenes::refusal(
            json!({"code": "unknown_method", "message": "no such method"}),
        ));
    }
    if op == Op::PluginAccessPrepare {
        // Save asks first whether a plugin turned on has a permission to sign.
        // These tests' Service Connections doesn't know the question, so the
        // plugin is turned on as before, and nothing here counts the asking.
        return Err(scenes::refusal(
            json!({"code": "unknown_method", "message": "no such method"}),
        ));
    }
    let mut seen = calls.borrow_mut();
    let count = seen.iter().filter(|(sent, _)| *sent == op).count();
    seen.push((op, params.clone()));
    let reply = match op {
        Op::ProjectGetPack => json!({"result":{"project_id":"pj-atlas", "state":"unset"}}),
        Op::ProjectsEnumerate => scenes::folder_reply("before-add"),
        Op::RoutingHeadChoices => json!({"result": {
            "catalog_version": "41", "runner_module": params["runner_module"], "models": [],
        }}),
        Op::AgentRename => {
            return Err(scenes::refusal(
                scenes::write_case("rename-name-taken")["reply"].clone(),
            ));
        }
        Op::AgentSetAvatar => {
            return Err(scenes::refusal(
                scenes::write_case("avatar-declined")["reply"].clone(),
            ));
        }
        Op::CoreAgentPersonaChoices => crate::dialog::agent_scenes::value(include_str!(
            "../../../fixtures/agent-persona-v1/choices-catalog.json"
        ))["reply"]
            .clone(),
        Op::CoreAgentSetPersona => {
            json!({"result":{"agent_id": params["agent_id"], "persona": params["persona"], "plan_sent": false}})
        }
        Op::AgentDispose => scenes::write_case("dispose-agent")["reply"].clone(),
        Op::CoreAgentOpenWork => {
            json!({"result":{"open_work":[], "total":if count == 1 { 2 } else { 0 }}})
        }
        // What the Alfonso is made of, for the pages that show it:
        // Prefrontal's pinned sample.
        Op::CoreAgentConfiguration => {
            crate::dialog::persona_config::scenes::case("fresh")["reply"].clone()
        }
        // The roles its workers run, which the configuration page shows:
        // Prefrontal's pinned sample, with a role from its persona.
        Op::CoreWorkerRoles => crate::dialog::persona_config::scenes::roles_reply(
            crate::dialog::persona_config::scenes::ROLES_DELEGATE,
        ),
        // The plugins installed on this computer, which the configuration
        // page shows: Service Connections' pinned list of two, one on.
        Op::PluginAccessList => crate::dialog::persona_config::scenes::plugins_reply("granted"),
        // The abilities installed on this computer, which the configuration
        // page shows: Browser and Computer Use's pinned list of three, none
        // on, so opening the page reads no ability's choices.
        Op::AbilityAccessList => serde_json::from_str(
            crate::dialog::persona_config::ability_scenes::reply("list.none"),
        )
        .expect("the pinned ability list"),
        // Prefrontal stores the purpose trimmed, as its sample answers.
        Op::CoreAgentSetPurpose => json!({"result":{
            "agent_id": params["agent_id"],
            "purpose": params["purpose"].as_str().map(str::trim),
        }}),
        // A change of whom a head reports to: the person declines the
        // computer's check the first time, as Prefrontal's sample answers,
        // and passes it after.
        Op::CoreAgentSetSupervisor if count == 0 => {
            return Err(scenes::refusal(
                place::supervisor_sample("set-declined")["reply"].clone(),
            ));
        }
        Op::CoreAgentSetSupervisor => {
            let mut reply = place::supervisor_sample("set")["reply"].clone();
            reply["result"]["supervisor_agent_id"] = params["supervisor_agent_id"].clone();
            reply
        }
        _ => panic!("unexpected call: {}", op.name()),
    };
    Ok(reply.to_string().into_bytes())
}

pub(in crate::dialog) fn sent(calls: &Calls, op: Op) -> Vec<Value> {
    calls
        .borrow()
        .iter()
        .filter(|(sent, _)| *sent == op)
        .map(|(_, p)| p.clone())
        .collect()
}

/// Prefrontal's pinned list of move targets `name`, in the live reply's
/// `{"result": …}` shape.
pub(in crate::dialog) fn targets_answer(name: &str) -> Value {
    // The lists of moves that leave older messages in place are a later set.
    let set = if name.starts_with("targets-sealed-") {
        "harness-switch-targets-v2"
    } else {
        "harness-switch-targets-v1"
    };
    let path = format!("{}/fixtures/{set}/{name}", env!("CARGO_MANIFEST_DIR"));
    let sample: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    json!({"result": sample["replies"][0]})
}

pub(in crate::dialog) fn show(rt: &mut Runtime<App>, id: &str) {
    rt.update(|s, tx| open(s, id, tx));
    settle(rt, 4);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).map(Opened::agent),
        Some(id)
    );
}

pub(in crate::dialog) fn element(
    rt: &Runtime<App>,
    test: impl Fn(&ElementInfo) -> bool,
) -> Option<ElementInfo> {
    rt.elements().into_iter().find(|e| !e.exiting && test(e))
}

pub(in crate::dialog) fn text(rt: &Runtime<App>, words: &str) -> bool {
    element(rt, |e| e.text.as_deref() == Some(words)).is_some()
}

pub(super) fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent::from(key));
    settle(rt, 3);
}

/// The page of the details that `key` stands on; none for a control that
/// stands beside every page, or on one that opens inside.
fn page_of(key: &str) -> Option<Part> {
    match key {
        own_bot::BUTTON => Some(Part::GitHub),
        window::MEMORIES => Some(Part::Memory),
        RENAME | PERSONA | PURPOSE_CHANGE | REPORTS_OPEN | window::PROJECT => Some(Part::About),
        super::harness::MOVE | super::computer::MOVE | questions::FIELD => Some(Part::About),
        super::folders::PICK | super::folders::ADD | super::browse::OPEN => Some(Part::Folders),
        _ if key.starts_with("details-folder") => Some(Part::Folders),
        // A tab of the page of its own is a page here.
        _ => alfonso_core::panes::persona_config::Tab::ALL
            .into_iter()
            .find(|tab| crate::dialog::persona_config::tab_key(*tab) == key)
            .map(Part::of),
    }
}

/// Whether the list of pages is drawn, with what the Fonso is made of in it.
pub(in crate::dialog) fn made_of_shown(rt: &Runtime<App>) -> bool {
    rect_of(rt, &window::list_key(Part::Tools)).is_some()
}

/// Opens a page from the list, as a person does.
pub(crate) fn turn_to(rt: &mut Runtime<App>, part: Part) {
    let rect = rect_of(rt, &window::list_key(part)).expect("the page's place in the list");
    click(rt, rect);
    settle(rt, 3);
}

pub(in crate::dialog) fn press(rt: &mut Runtime<App>, key: &str) {
    if rect_of(rt, key).is_none()
        && let Some(part) = page_of(key)
    {
        turn_to(rt, part);
        if rect_of(rt, key).is_none() && key.starts_with("persona-config-tab-") {
            return;
        }
    }
    bring_into_sight(rt, key);
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("control {key} is missing"));
    click(rt, rect);
    settle(rt, 4);
}

/// Scrolls the shown page to `key`, as a person does to press what stands
/// below its foot.
fn bring_into_sight(rt: &mut Runtime<App>, key: &str) {
    let (Some([_, top, _, high]), Some([_, y, _, h])) =
        (rect_of(rt, window::SCROLL), rect_of(rt, key))
    else {
        return;
    };
    let on_page = element(rt, |e| e.key.as_deref() == Some(key)).is_some_and(|control| {
        element(rt, |e| e.key.as_deref() == Some(window::SCROLL))
            .is_some_and(|page| control.path.starts_with(&page.path))
    });
    if on_page && (y < top || y + h > top + high) {
        rt.update(|_, tx| tx.scroll_into_view_in(window::SCROLL, key));
        settle(rt, 3);
    }
}

fn rename_as(rt: &mut Runtime<App>, name: &str) {
    press(rt, RENAME);
    key(rt, Key::Text(name.into()));
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().edit.text,
        name
    );
    press(rt, SAVE);
}

/// A window that a script drives can have a link. It must then read, or the
/// dialog would show "reading" forever; it must never write.
#[test]
fn details_in_a_look_only_window_with_a_link_reads_and_writes_nothing() {
    let (mut rt, id, calls) = window();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    show(&mut rt, &id);
    assert_eq!(
        sent(&calls, Op::ProjectGetPack).len(),
        1,
        "a look-only window with a link did not read the memory pack"
    );
    press(&mut rt, RETIRE);
    assert_eq!(
        sent(&calls, Op::CoreAgentOpenWork).len(),
        1,
        "a look-only window with a link did not read the open work"
    );
    let at = start_hold(&mut rt);
    seconds(&mut rt, 3.25);
    release(&mut rt, at);
    for write in [Op::AgentDispose, Op::AgentRename, Op::CoreAgentSetPersona] {
        assert!(
            sent(&calls, write).is_empty(),
            "a look-only window sent {}",
            write.name()
        );
    }
}

#[test]
fn details_rename_uses_one_authorized_request_and_keeps_a_refused_name() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    rename_as(&mut rt, "neri");
    let sent = sent(&calls, Op::AgentRename);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["agent_id"], id);
    assert_eq!(sent[0]["name"], "neri");
    assert!(sent[0]["request_key"].is_string());
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert!(text(
        &rt,
        "Another Fonso in this workspace already has that name."
    ));
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).unwrap().edit.text,
        "neri"
    );
    key(&mut rt, Key::Escape);
    assert!(matches!(
        opened(&rt.state, crate::state::FIRST).unwrap().page,
        Page::Rows
    ));
    key(&mut rt, Key::Escape);
    assert!(opened(&rt.state, crate::state::FIRST).is_none());
}

#[test]
fn details_rename_cannot_leave_without_the_gate() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
    rename_as(&mut rt, "neri");
    assert!(
        sent(&calls, Op::AgentRename).is_empty(),
        "a name left while the input gate refused its press"
    );
}

#[test]
fn details_prompt_refusal_changes_no_name_or_field() {
    for (reply, notice) in [
        (
            scenes::write_case("agent.rename-cancel")["reply"].clone(),
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        (
            scenes::write_case("agent.rename-cant-show")["reply"].clone(),
            alfonso_core::wire::projects::presence_words("operator_presence_unavailable").unwrap(),
        ),
        // The identity service (Entorhinal) recorded a busy reply only for
        // project registration. Rename uses the same system prompt, so the
        // reply built here has the same three members.
        (
            json!({"code":"operator_confirmation_busy", "detail":null, "message":"another operator confirmation is outstanding"}),
            "Verify it\u{2019}s you is already open for something else. Answer it, then try again.",
        ),
    ] {
        let (mut rt, id, _) = window();
        let name = rt.state.agent(&id).unwrap().name.clone();
        let other_calls = Calls::default();
        rt.update(|s, _| {
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                if op == Op::AgentRename {
                    Err(scenes::refusal(reply.clone()))
                } else {
                    default_reply(&other_calls, op, params)
                }
            }));
        });
        show(&mut rt, &id);
        rename_as(&mut rt, "Miriam");
        assert!(
            text(&rt, notice),
            "a declined write must show its refusal beside the field"
        );
        assert_eq!(rt.state.agent(&id).unwrap().name, name);
        assert_eq!(
            opened(&rt.state, crate::state::FIRST).unwrap().edit.text,
            "Miriam"
        );
        assert!(matches!(
            opened(&rt.state, crate::state::FIRST).unwrap().page,
            Page::Rename(_)
        ));
    }
}

/// A field taller than its one line of text draws that line, and the
/// placeholder with it, in the middle of the box. Rune puts it at the top
/// unless asked, which left "Search personas" sitting high in its box. The
/// hire form's Name and the import sheet's names are checked the same way
/// in their own tests.
#[test]
fn details_persona_search_text_sits_in_the_middle_of_its_box() {
    let (mut rt, id, _) = window();
    show(&mut rt, &id);
    press(&mut rt, PERSONA);
    settle(&mut rt, 3);
    crate::screen_tests::assert_line_in_the_middle(&rt, SEARCH);
}

#[test]
fn details_persona_picker_opens_with_choices_in_its_first_frame() {
    use std::time::{Duration, Instant};

    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    // No answer to a call made after entering the picker can hide a flash.
    rt.update(|s, _| s.data.agent_dialogs.held_details_replies = Some(Vec::new()));
    for _ in 0..2 {
        let change = rect_of(&rt, PERSONA).unwrap();
        click(&mut rt, change);
        let deadline = Instant::now() + Duration::from_secs(2);
        while rect_of(&rt, SEARCH).is_none() {
            assert!(Instant::now() < deadline, "the persona picker did not open");
            rt.frame(0.);
        }
        assert!(
            !text(&rt, "Reading the personas on this computer…"),
            "the picker showed a waiting line on its first frame"
        );
        assert!(
            text(&rt, "@example/persona"),
            "the picker did not show the current choice on its first frame"
        );
        key(&mut rt, Key::Escape);
    }
    assert_eq!(sent(&calls, Op::CoreAgentPersonaChoices).len(), 1);
}

#[test]
fn details_persona_apply_buttons_send_one_choice_and_read_it_back_once() {
    for apply in [Apply::Now, Apply::NextRefresh] {
        let (mut rt, id, calls) = window();
        show(&mut rt, &id);
        press(&mut rt, PERSONA);
        assert_eq!(sent(&calls, Op::CoreAgentPersonaChoices).len(), 1);
        key(&mut rt, Key::Text("engineering".into()));
        assert_eq!(
            sent(&calls, Op::CoreAgentPersonaChoices).len(),
            1,
            "search reads nothing"
        );
        press(&mut rt, draw::apply_key(apply));
        assert_eq!(
            sent(&calls, Op::CoreAgentSetPersona),
            [json!({"agent_id":id,"apply":apply.wire(),"persona":"swe-head"})]
        );
        assert_eq!(sent(&calls, Op::CoreAgentPersonaChoices).len(), 2);
        assert!(matches!(
            opened(&rt.state, crate::state::FIRST).unwrap().page,
            Page::Rows
        ));
        assert_eq!(text(&rt, rules::NEXT_REFRESH), apply == Apply::NextRefresh);
        assert!(element(&rt, |e| e.key.as_deref() == Some(PERSONA) && e.focused).is_some());
    }
}

#[test]
fn details_persona_default_reply_clears_the_previous_persona() {
    let (mut rt, id, calls) = window();
    let catalog: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-persona-v1/details-catalog.json"
    ))
    .unwrap();
    let (detail, _) =
        alfonso_core::wire::details::details(catalog["reply"].to_string().as_bytes()).unwrap();
    let mut restored: Value = serde_json::from_str(include_str!(
        "../../../fixtures/agent-persona-v1/set-from-catalog.json"
    ))
    .unwrap();
    restored["reply"]["result"]["agent_id"] = json!(id);
    let agent = id.clone();
    let seen = calls.clone();
    rt.update(move |s, _| {
        s.data.details.by_agent.insert(agent, detail);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op == Op::CoreAgentSetPersona {
                seen.borrow_mut().push((op, params));
                Ok(restored["reply"].to_string().into_bytes())
            } else {
                default_reply(&seen, op, params)
            }
        }));
    });
    show(&mut rt, &id);
    press(&mut rt, PERSONA);
    key(&mut rt, Key::Text("engineering".into()));
    press(&mut rt, draw::apply_key(Apply::Now));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !matches!(
        opened(&rt.state, crate::state::FIRST).unwrap().page,
        Page::Rows
    ) {
        assert!(
            std::time::Instant::now() < deadline,
            "the default reply should return to Details"
        );
        rt.frame(0.);
    }
    assert!(rt.state.data.details.by_agent[&id].persona.is_none());
    let writes = sent(&calls, Op::CoreAgentSetPersona);
    assert_eq!(writes.len(), 1);
    assert!(
        writes[0]["persona"].is_string(),
        "the picker never sends null"
    );
}

fn start_hold(rt: &mut Runtime<App>) -> (f32, f32) {
    let [x, y, w, h] = rect_of(rt, HOLD).expect("the retire hold");
    let at = (x + w / 2., y + h / 2.);
    rt.pointer_move(at.0, at.1);
    rt.pointer_down(at.0, at.1);
    rt.frame(0.);
    at
}

fn release(rt: &mut Runtime<App>, at: (f32, f32)) {
    rt.pointer_up(at.0, at.1);
    rt.frame(0.);
}

/// Holds the retire button for as long as it asks.
pub(super) fn hold_retire(rt: &mut Runtime<App>) {
    let at = start_hold(rt);
    seconds(rt, alfonso_core::hold::DURATION.as_secs_f64() + 0.25);
    release(rt, at);
    settle(rt, 2);
}

fn seconds(rt: &mut Runtime<App>, secs: f64) {
    for _ in 0..(secs * 20.).round() as usize {
        rt.frame(0.05);
    }
}

#[test]
fn details_retire_needs_the_entire_hold_and_a_live_gate() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    press(&mut rt, RETIRE);
    let at = start_hold(&mut rt);
    assert!(
        sent(&calls, Op::AgentDispose).is_empty(),
        "a retire left on the initial press, without a hold"
    );
    seconds(&mut rt, 0.25);
    release(&mut rt, at);
    seconds(&mut rt, 3.25);
    assert!(
        sent(&calls, Op::AgentDispose).is_empty(),
        "a short retire hold sent a request"
    );
    let at = start_hold(&mut rt);
    seconds(&mut rt, 1.45);
    assert!(
        sent(&calls, Op::AgentDispose).is_empty(),
        "the hold has not finished"
    );
    seconds(&mut rt, 0.25);
    release(&mut rt, at);
    assert_eq!(sent(&calls, Op::AgentDispose).len(), 1);

    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    press(&mut rt, RETIRE);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let at = start_hold(&mut rt);
    seconds(&mut rt, 1.75);
    release(&mut rt, at);
    assert!(
        sent(&calls, Op::AgentDispose).is_empty(),
        "a window driven for a picture retired a Fonso"
    );
}

#[test]
fn details_cleanup_reads_at_three_seconds_and_only_again_on_press() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    press(&mut rt, RETIRE);
    assert_eq!(sent(&calls, Op::CoreAgentOpenWork).len(), 1);
    let at = start_hold(&mut rt);
    // The cleanup timer starts at retirement, not when the pointer lifts.
    seconds(&mut rt, alfonso_core::hold::DURATION.as_secs_f64() + 0.25);
    release(&mut rt, at);
    assert!(text(
        &rt,
        &rules::retired(&rt.state.agent(&id).unwrap().name)
    ));
    seconds(&mut rt, 2.5);
    assert_eq!(sent(&calls, Op::CoreAgentOpenWork).len(), 1);
    seconds(&mut rt, 0.5);
    assert_eq!(
        sent(&calls, Op::CoreAgentOpenWork).len(),
        2,
        "the first cleanup read must not schedule another"
    );
    assert!(text(&rt, &rules::cancelling(2)));
    seconds(&mut rt, 9.);
    assert_eq!(
        sent(&calls, Op::CoreAgentOpenWork).len(),
        2,
        "a timer re-read open work without Check again"
    );
    press(&mut rt, "details-check-again");
    assert_eq!(sent(&calls, Op::CoreAgentOpenWork).len(), 3);
    assert!(!text(&rt, &rules::cancelling(2)));
}

#[test]
fn details_reads_pack_once_per_opening_and_never_while_closed() {
    let (mut rt, id, calls) = window();
    settle(&mut rt, 5);
    assert!(calls.borrow().is_empty());
    for opening in 1..=2 {
        show(&mut rt, &id);
        assert_eq!(sent(&calls, Op::ProjectGetPack).len(), opening);
        assert_eq!(
            sent(&calls, Op::ProjectGetPack)[opening - 1]["project_id"],
            "pj-atlas"
        );
        // Entorhinal's answer landed: the project records no pack.
        assert!(matches!(
            &opened(&rt.state, crate::state::FIRST).unwrap().pack,
            Reading::Read(read) if read.state == projects::PackState::Unset
        ));
        // The details read no flows of their own: what the Alfonso is
        // made of lists them, on its Flows tab.
        for flows in [
            Op::BasalFlowOverview,
            Op::CorePersonaFlowsList,
            Op::BasalFlowTemplates,
        ] {
            assert!(sent(&calls, flows).is_empty(), "{} was read", flows.name());
        }
        let read = calls.borrow().len();
        key(&mut rt, Key::Escape);
        seconds(&mut rt, 3.25);
        assert_eq!(sent(&calls, Op::ProjectsEnumerate).len(), opening);
        assert_eq!(calls.borrow().len(), read, "no reads while closed");
    }
}

#[test]
fn details_all_three_openers_restore_the_keyboard() {
    let (mut rt, id, _) = window();
    rt.update(|s, _| s.show_pane_alone(id.clone(), alfonso_core::views::Component::Alfonso));
    settle(&mut rt, 4);
    let head = element(&rt, |e| {
        e.key
            .as_deref()
            .is_some_and(|key| key.starts_with("alfonso-details-head-"))
    })
    .expect("a Fonso head")
    .key
    .unwrap();
    let focused =
        |rt: &Runtime<App>| element(rt, |e| e.key.as_deref() == Some(&head) && e.focused).is_some();
    rt.update(|_, tx| tx.focus(head.clone(), true));
    settle(&mut rt, 3);
    assert!(focused(&rt));
    let name = rt.state.agent(&id).unwrap().name.clone();
    for entrance in ["pane", "rail", "command"] {
        match entrance {
            "pane" => key(&mut rt, Key::Enter),
            "rail" => {
                let [x, y, w, h] = rect_of(&rt, &format!("rail-{id}")).unwrap();
                rt.secondary_down(x + w / 2., y + h / 2.);
                rt.secondary_up(x + w / 2., y + h / 2.);
                settle(&mut rt, 3);
                let entry = element(&rt, |e| {
                    e.role == "menuitem" && e.label.as_deref() == Some("Details…")
                })
                .unwrap();
                click(&mut rt, entry.rect);
                settle(&mut rt, 5);
            }
            "command" => {
                rt.update(|s, _| crate::panes::commands::open(s, crate::state::FIRST));
                settle(&mut rt, 4);
                let label = rules::command_words(&name);
                assert!(!text(&rt, &label), "Details must not be in the shortlist");
                key(&mut rt, Key::Text(label.clone()));
                assert!(text(&rt, &label));
                key(&mut rt, Key::Enter);
                settle(&mut rt, 5);
            }
            _ => unreachable!(),
        }
        assert_eq!(
            opened(&rt.state, crate::state::FIRST).map(Opened::agent),
            Some(id.as_str()),
            "{entrance} opened the wrong dialog"
        );
        key(&mut rt, Key::Escape);
        assert!(opened(&rt.state, crate::state::FIRST).is_none());
        assert!(focused(&rt), "the {entrance} opening lost focus on close");
    }
}

/// Where the keyboard lands when the details open: on About in the list. Every
/// entrance opens them through `open`, and going back or forward to them
/// does too.
#[test]
fn details_opening_focus() {
    let (mut rt, id, _) = window();
    rt.update(|s, tx| open(s, &id, tx));
    settle(&mut rt, 3);
    assert_eq!(
        opened(&rt.state, crate::state::FIRST).map(Opened::agent),
        Some(id.as_str())
    );
    rt.update(|_, tx| {
        assert_eq!(tx.focused(), Some(window::list_key(Part::About).as_str()));
    });
}

/// Prefrontal's releases before the persona picker report no persona, and so
/// does a worker. The row then says so; it is never left empty beside its
/// button.
#[test]
fn details_says_when_prefrontal_reports_no_persona() {
    let (mut rt, id, _calls) = window();
    rt.update(|s, _| {
        // An answer that says nothing of a persona.
        s.data
            .details
            .by_agent
            .insert(id.clone(), Default::default());
    });
    show(&mut rt, &id);
    assert!(
        text(&rt, rules::PERSONA_NOT_REPORTED),
        "the Persona row was empty when no persona was reported"
    );
}

#[test]
fn details_retire_does_not_close_or_infer_success_when_the_fleet_loses_the_alfonso() {
    for arrival in ["before", "same poll", "lost answer"] {
        let (mut rt, id, calls) = window();
        let name = rt.state.agent(&id).unwrap().name.clone();
        show(&mut rt, &id);
        press(&mut rt, RETIRE);
        rt.update(|s, _| s.data.agent_dialogs.held_details_replies = Some(Vec::new()));
        let at = start_hold(&mut rt);
        seconds(&mut rt, 3.25);
        release(&mut rt, at);
        assert_eq!(sent(&calls, Op::AgentDispose).len(), 1);
        let pull = |s: &mut App, lose_answer: bool| {
            let mut replies = s.data.agent_dialogs.held_details_replies.take().unwrap();
            if lose_answer {
                let crate::source::agent_dialogs::Reply::Details(reply) = &mut replies[0] else {
                    panic!("expected retire reply")
                };
                let Answer::Retired(_, result) = &mut reply.answer else {
                    panic!("expected retire reply")
                };
                *result = Err(Failure::Unanswered);
            }
            s.data.agent_dialogs.replies.append(&mut replies);
        };
        rt.update(|s, tx| {
            s.model.agents.retain(|agent| agent.id != id);
            assert!(!crate::dialog::close_if_away(s, tx));
            if arrival == "same poll" {
                pull(s, false);
            }
        });
        settle(&mut rt, 4);
        if arrival != "same poll" {
            assert!(
                !text(&rt, &rules::retired(&name)),
                "disappearance is not a dispose answer"
            );
            rt.update(|s, _| pull(s, arrival == "lost answer"));
            settle(&mut rt, 4);
        }
        assert!(opened(&rt.state, crate::state::FIRST).is_some());
        assert_eq!(text(&rt, &rules::retired(&name)), arrival != "lost answer");
        assert_eq!(text(&rt, rules::UNANSWERED), arrival == "lost answer");
        if arrival == "lost answer" {
            let at = start_hold(&mut rt);
            seconds(&mut rt, 3.25);
            release(&mut rt, at);
            let sent = sent(&calls, Op::AgentDispose);
            assert_eq!(sent.len(), 2);
            assert_eq!(sent[0], sent[1], "the retry must keep its once-only key");
        }
    }
}

#[test]
fn details_retire_distinguishes_empty_work_and_asks_from_unknown() {
    for (asks_known, work_known) in [(true, true), (true, false), (false, true)] {
        let (mut rt, id, _) = window();
        rt.update(|s, _| {
            s.data.residences.rows.remove(&id);
            s.model.asks.retain(|ask| ask.agent != id);
            s.data.asks.pending.read = asks_known;
            let calls = Calls::default();
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                if op == Op::CoreAgentOpenWork && !work_known {
                    Err(scenes::refusal(json!({"code":"agent_not_found","message":"No Fonso has this id on this computer."})))
                } else { default_reply(&calls, op, params) }
            }));
        });
        show(&mut rt, &id);
        press(&mut rt, RETIRE);
        let name = &rt.state.agent(&id).unwrap().name;
        assert_eq!(
            text(&rt, &rules::nothing_open(name)),
            asks_known && work_known
        );
        assert_eq!(text(&rt, rules::ASKS_FAILED), !asks_known);
        assert_eq!(text(&rt, rules::WORK_FAILED), !work_known);
        assert!(rect_of(&rt, HOLD).is_some());
    }
}

#[test]
fn details_retire_draws_the_total_and_no_individual_titles() {
    let (mut rt, id, calls) = window();
    rt.update(|s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op == Op::CoreAgentOpenWork {
                Ok(br#"{"result":{"open_work":[{"id":"one","kind":"worker","state":"running","title":"Repair the fleet"}],"total":72}}"#.to_vec())
            } else {
                default_reply(&calls, op, params)
            }
        }));
    });
    show(&mut rt, &id);
    press(&mut rt, RETIRE);
    assert!(text(&rt, "72 pieces of delegated work are open"));
    assert!(text(&rt, "cancelled"));
    assert!(text(&rt, "1 chat is open"));
    assert!(!rt.elements().iter().any(|e| {
        e.text
            .as_ref()
            .is_some_and(|text| text.contains("Repair the fleet"))
    }));
}

#[test]
fn details_scenes_draw_held_facts_and_the_three_pinned_pack_states() {
    for (name, note) in [
        ("details-rest", None),
        (
            "details-memory-missing",
            Some("Its files aren't on this computer."),
        ),
        ("details-memory-blocked", Some("This version is blocked.")),
    ] {
        let (mut rt, _, _) = window();
        let scene = crate::scene_table::picture_scenes()
            .iter()
            .find(|(key, _)| *key == name)
            .unwrap()
            .1;
        rt.update(|s, _| scene(s));
        settle(&mut rt, 4);
        turn_to(&mut rt, Part::About);
        for fact in [
            "mac-garden",
            "OpenCode 2",
            "Its project, in the workspace Bakehouse",
        ] {
            assert!(text(&rt, fact), "{name}: {fact}");
        }
        turn_to(&mut rt, Part::Memory);
        for word in [
            "Its files aren't on this computer.",
            "This version is blocked.",
        ] {
            assert_eq!(text(&rt, word), note == Some(word), "{name}");
        }
    }
}

/// When the project records no pack, Magic Context still keeps the
/// project's memories, and the Memory row says the pack its meta row for the
/// Alfonso's own chat names, never "None".
#[test]
fn details_memory_row_says_the_pack_magic_context_uses_when_none_is_recorded() {
    let in_row = |rt: &Runtime<App>, words: &str| {
        let Some([_, y, _, h]) = rect_of(rt, "details-memory-row") else {
            return false;
        };
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.text.as_deref() == Some(words)
                && e.rect[1] >= y
                && e.rect[1] + e.rect[3] <= y + h
        })
    };
    for (name, title, detail) in [
        (
            "details-memory-built-in",
            "Built-in memory",
            "Magic Context keeps this project's memories with its built-in pack for software projects. No other pack is set.",
        ),
        (
            "details-memory-unresolved",
            "No memory pack for this kind of project",
            "Saved memories stay and can be searched. New ones are not saved until a pack for this kind of project is installed.",
        ),
    ] {
        let (mut rt, _, _) = window();
        let scene = crate::scene_table::picture_scenes()
            .iter()
            .find(|(key, _)| *key == name)
            .unwrap()
            .1;
        rt.update(|s, _| scene(s));
        settle(&mut rt, 2);
        turn_to(&mut rt, Part::Memory);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        while !in_row(&rt, title) {
            assert!(
                std::time::Instant::now() < deadline,
                "{name}: the Memory row never said {title:?}"
            );
            rt.frame(0.);
        }
        for words in [detail, "Its project is Atlas."] {
            assert!(in_row(&rt, words), "{name}: {words:?}");
        }
        assert!(!in_row(&rt, "None"), "{name}");
    }
}

/// Save on a new name while the app has no link. Nothing goes out, and the
/// row says that the change wasn't sent. The next press sends it once.
#[test]
fn a_rename_the_app_could_not_send_says_that_it_was_not_sent() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    press(&mut rt, RENAME);
    key(&mut rt, Key::Text("neri".into()));
    let mut link = None;
    rt.update(|s, _| link = s.data.agent_dialogs.calls.take());
    press(&mut rt, SAVE);
    assert!(text(&rt, "The change wasn\u{2019}t sent."));
    assert!(!text(&rt, "The change may not have been made."));
    assert!(sent(&calls, Op::AgentRename).is_empty());
    rt.update(|s, _| s.data.agent_dialogs.calls = link);
    // Long enough that the next press is no double press.
    seconds(&mut rt, 1.);
    assert!(
        sent(&calls, Op::AgentRename).is_empty(),
        "sent again by itself"
    );
    press(&mut rt, SAVE);
    assert_eq!(sent(&calls, Op::AgentRename).len(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 2, "one a press");
}
