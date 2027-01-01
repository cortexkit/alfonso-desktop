use std::{cell::RefCell, rc::Rc};

use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use rune::{ElementInfo, KeyEvent, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::screen_tests::{click, rect_of, settle, window_of};

tests_in! { details: mod browse; }
tests_in! { details: mod computer; }
tests_in! { details: mod flows; }
tests_in! { details: mod folders; }
tests_in! { details: mod harness; }
tests_in! { details: mod harness_names; }
tests_in! { details: mod hire; }
tests_in! { details: mod history; }
tests_in! { details: mod pending_persona; }
mod place;
tests_in! { details: mod rail; }
tests_in! { details: mod remote_scenes; }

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
pub(super) fn bring_into_sight(rt: &mut Runtime<App>, key: &str) {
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
            Page::Identity(_)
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
fn details_persona_shows_a_waiting_version_until_the_runner_takes_it() {
    let (mut rt, id, _) = window();
    let read = |record| {
        let value: Value = serde_json::from_str(record).unwrap();
        alfonso_core::wire::details::details(value["reply"].to_string().as_bytes())
            .unwrap()
            .0
    };
    let pending = read(include_str!(
        "../../../fixtures/agent-persona-v1-0.1.1/details-pending-version.json"
    ));
    let agent = id.clone();
    rt.update(move |s, _| {
        s.data.details.by_agent.insert(agent, pending);
    });
    show(&mut rt, &id);
    assert!(text(&rt, "Notes"));
    assert!(text(&rt, "Its persona · @example/persona-notes 1.0.0"));
    let waiting = format!(
        "Notes 2.0.0 counts from {}’s next refresh.",
        rt.state.agent(&id).unwrap().name
    );
    assert!(text(&rt, &waiting));
    let applied = read(include_str!(
        "../../../fixtures/agent-persona-v1-0.1.1/details-persona-applied.json"
    ));
    rt.update(move |s, _| {
        s.data.details.by_agent.insert(id, applied);
    });
    settle(&mut rt, 3);
    assert!(text(&rt, "Notes"));
    assert!(!text(&rt, &waiting));
}

#[test]
fn details_persona_apply_buttons_send_one_choice_and_read_it_back_once() {
    for apply in [Apply::Now, Apply::NextRefresh] {
        let (mut rt, id, calls) = window();
        // The choices say the catalog persona is current. The ordinary
        // sample is already running SWE head, so selecting it would not
        // leave a change waiting for the runner.
        let catalog: Value = serde_json::from_str(include_str!(
            "../../../fixtures/agent-persona-v1/details-catalog.json"
        ))
        .unwrap();
        let (detail, _) =
            alfonso_core::wire::details::details(catalog["reply"].to_string().as_bytes()).unwrap();
        let agent = id.clone();
        rt.update(move |s, _| {
            s.data.details.by_agent.insert(agent, detail);
        });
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
        assert!(text(
            &rt,
            &format!(
                "SWE head counts from {}’s next refresh.",
                rt.state.agent(&id).unwrap().name
            )
        ));
        assert_eq!(
            rt.state.data.details.by_agent[&id]
                .persona
                .as_ref()
                .unwrap()
                .id,
            "@example/persona"
        );
        assert_eq!(
            rt.state.data.details.by_agent[&id]
                .persona_pending
                .as_ref()
                .unwrap()
                .id,
            "swe-head"
        );
        assert!(element(&rt, |e| e.key.as_deref() == Some(PERSONA) && e.focused).is_some());
    }
}

#[test]
fn details_persona_refusal_proves_storage_before_offering_the_same_change_again() {
    for (stored, fail_first_readback, expected_reads) in
        [(true, false, 1), (false, false, 2), (false, true, 3)]
    {
        let (mut rt, id, calls) = window();
        let seen = calls.clone();
        rt.update(move |s, _| {
            s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
                let writes = sent(&seen, Op::CoreAgentSetPersona).len();
                if op == Op::CoreAgentSetPersona && writes == 0 {
                    seen.borrow_mut().push((op, params));
                    // This is a handwritten refusal, including the service's proof of storage when present.
                    let mut reply = json!({"code": "runner_head_refresh_changed", "message": "Sending the new plan failed."});
                    if stored {
                        reply["detail"] = json!({"stored": true});
                    }
                    return Err(scenes::refusal(reply));
                }
                if op == Op::CoreAgentPersonaChoices && writes == 1 {
                    let reads = sent(&seen, op).len();
                    let reply = default_reply(&seen, op, params)?;
                    if fail_first_readback && reads == 1 {
                        return Ok(b"{}".to_vec());
                    }
                    let mut reply: Value = serde_json::from_slice(&reply).unwrap();
                    for choice in reply["result"]["choices"].as_array_mut().unwrap() {
                        choice["current"] = json!(choice["id"] == "swe-head");
                    }
                    return Ok(reply.to_string().into_bytes());
                }
                default_reply(&seen, op, params)
            }));
        });
        show(&mut rt, &id);
        press(&mut rt, PERSONA);
        key(&mut rt, Key::Text("engineering".into()));
        press(&mut rt, draw::apply_key(Apply::Now));
        if fail_first_readback {
            wait_for_persona_control(&mut rt, draw::PERSONA_CHECK);
            assert!(text(&rt, rules::FAILED_SAVED_PERSONA));
            press(&mut rt, draw::PERSONA_CHECK);
        }
        wait_for_persona_control(&mut rt, draw::PERSONA_RETRY);
        let name = &rt.state.agent(&id).unwrap().name;
        assert!(text(
            &rt,
            &format!("The new persona is saved, but {name} doesn’t have it yet.")
        ));
        assert_eq!(
            sent(&calls, Op::CoreAgentPersonaChoices).len(),
            expected_reads
        );
        let writes = sent(&calls, Op::CoreAgentSetPersona);
        assert_eq!(writes.len(), 1, "checking storage must not resend a write");
        press(&mut rt, draw::PERSONA_RETRY);
        assert_eq!(
            sent(&calls, Op::CoreAgentSetPersona),
            [writes[0].clone(), writes[0].clone()]
        );
    }
}

fn wait_for_persona_control(rt: &mut Runtime<App>, control: &str) {
    for _ in 0..120 {
        if rect_of(rt, control).is_some() {
            return;
        }
        settle(rt, 1);
    }
    panic!("the persona picker did not draw {control}");
}

#[test]
fn details_persona_default_reply_does_not_replace_the_active_revision() {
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
    let held = &rt.state.data.details.by_agent[&id];
    assert_eq!(held.persona.as_ref().unwrap().id, "@example/persona");
    assert!(held.persona_pending.is_none());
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
fn details_retire_automation_read_keeps_the_hold_in_place() {
    let (mut rt, id, calls) = window_sized((1440., 900.));
    show(&mut rt, &id);
    press(&mut rt, RETIRE);
    assert!(text(&rt, "Its reminders and automations are removed, too."));
    let before = rect_of(&rt, HOLD).expect("the retire hold before the overview");
    rt.update(|s, _| scenes::hold_retiring_flows(s, &id));
    for _ in 0..120 {
        if text(&rt, "2 automations") {
            break;
        }
        settle(&mut rt, 1);
    }
    assert!(text(&rt, "2 automations"));
    assert!(!text(
        &rt,
        "Its reminders and automations are removed, too."
    ));
    assert_eq!(rect_of(&rt, HOLD), Some(before));
    assert!(sent(&calls, Op::AgentDispose).is_empty());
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
            // It has no automations; not knowing them says so on its own.
            let now = s.fleet_model().now;
            let none = alfonso_core::wire::flows::overview(&json!({"as_of_ms": now, "flows": []}));
            (s.data.flows).apply_list(Some(id.clone()), Ok(none.unwrap()));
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
            Some("Its files aren’t on this computer."),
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
            "Its files aren’t on this computer.",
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
            "Magic Context keeps this project’s memories with its built-in pack for software projects. No other pack is set.",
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

/// The answer to a new name comes while a question that the person reached by
/// its notification covers the details. The page has it once it is in front
/// again, with the name still in its field.
#[test]
fn a_rename_answered_under_a_question_lands_in_the_details() {
    let (mut rt, id, calls) = window();
    show(&mut rt, &id);
    rt.update(|s, _| s.data.agent_dialogs.held_details_replies = Some(Vec::new()));
    rename_as(&mut rt, "neri");
    assert_eq!(sent(&calls, Op::AgentRename).len(), 1);
    let refused = "Another Fonso in this workspace already has that name.";
    assert!(!text(&rt, refused));
    let asks = rt.state.model.asks.iter();
    let mut asks = asks.filter(|ask| ask.hire.is_none());
    let question = asks.next().expect("the sample has a question").id.clone();
    crate::screen_tests::click_notification(&mut rt, &question);
    rt.update(|s, _| {
        let mut replies = s.data.agent_dialogs.held_details_replies.take().unwrap();
        s.data.agent_dialogs.replies.append(&mut replies);
        s.wake_for_poll();
    });
    settle(&mut rt, 3);
    assert!(matches!(
        &*rt.state.windows.first().dialog,
        Some(Dialog::Ask(opened)) if opened.id == question
    ));
    key(&mut rt, Key::Escape);
    settle(&mut rt, 3);
    assert!(text(&rt, refused), "the answer was lost");
    let held = opened(&rt.state, crate::state::FIRST).unwrap();
    assert_eq!(held.edit.text, "neri");
    assert_eq!(sent(&calls, Op::AgentRename).len(), 1, "sent again");
}

/// Prefrontal's recorded list with a private persona, with the versions
/// `marks` of it: the Fonso runs none of them.
fn private_choices(marks: &[&str]) -> Value {
    let mut record = crate::dialog::agent_scenes::value(include_str!(
        "../../../fixtures/agent-persona-v1-hire-app-v1.13/choices-local.json"
    ));
    let served = record["reply"]["result"]["choices"].as_array_mut().unwrap();
    let mut private = served.pop().unwrap();
    private["current"] = json!(false);
    served[1]["current"] = json!(true);
    for mark in marks {
        let digest = mark.repeat(32);
        let mut choice = private.clone();
        choice["source"]["digest"] = json!(digest);
        choice["selector"]["version"] = json!(digest);
        served.push(choice);
    }
    record["reply"].clone()
}

/// This computer's list with the versions `marks` of that persona, the last
/// one the newest.
fn private_versions(marks: &[&str]) -> alfonso_core::wire::persona_authoring::private::PersonaList {
    let name = "local:persona-notes";
    let rows: Vec<Value> = marks
        .iter()
        .enumerate()
        .map(|(at, mark)| {
            let digest = mark.repeat(32);
            json!({
                "created_at_ms": 0, "updated_at_ms": 0, "description": "Notes.",
                "digest": digest, "id": name, "name": name, "latest": at + 1 == marks.len(),
                "lineage": "<lineage>", "extends": null, "forked_from": null,
                "selectable": true, "selector": {"package": name, "version": digest},
                "slot": format!("{name}@{digest}"),
                "source": {"digest": digest, "kind": "local"},
                "title": "Desk notes", "version": at + 1,
            })
        })
        .collect();
    let reply = serde_json::to_vec(&json!({"result": {"personas": rows}})).unwrap();
    alfonso_core::wire::persona_authoring::private::list_reply(Ok(&reply)).unwrap()
}

/// The details of a Fonso whose list of personas answers `choices`, whatever
/// it holds then.
fn window_over(choices: &Rc<RefCell<Value>>, marks: &[&str]) -> (Runtime<App>, String, Calls) {
    let (mut rt, id, calls) = window();
    let (seen, choices, list) = (calls.clone(), choices.clone(), private_versions(marks));
    rt.update(move |s, _| {
        crate::source::persona_list::scene(s, list);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            if op == Op::CoreAgentPersonaChoices {
                seen.borrow_mut().push((op, params));
                return Ok(choices.borrow().to_string().into_bytes());
            }
            default_reply(&seen, op, params)
        }));
    });
    show(&mut rt, &id);
    (rt, id, calls)
}

/// A persona the person made is given to a Fonso, now or at its next refresh,
/// by the selector the list gave, and its page then calls it by its title.
#[test]
fn a_private_persona_is_given_to_a_fonso_from_its_page() {
    for apply in [Apply::Now, Apply::NextRefresh] {
        let choices = Rc::new(RefCell::new(private_choices(&["a1"])));
        let (mut rt, id, calls) = window_over(&choices, &["a1"]);
        press(&mut rt, PERSONA);
        assert!(text(&rt, "Desk notes"));
        assert!(!text(&rt, "local:persona-notes"));
        key(&mut rt, Key::Text("desk".into()));
        press(&mut rt, draw::apply_key(apply));
        assert_eq!(
            sent(&calls, Op::CoreAgentSetPersona),
            [json!({
                "agent_id": id, "apply": apply.wire(),
                "persona": {"package": "local:persona-notes", "version": "a1".repeat(32)},
            })]
        );
        // The answer names the persona as the request did, so the change is
        // known to be made.
        assert!(matches!(
            opened(&rt.state, crate::state::FIRST).unwrap().page,
            Page::Rows
        ));
        assert!(
            text(
                &rt,
                &format!(
                    "Desk notes counts from {}’s next refresh.",
                    rt.state.agent(&id).unwrap().name
                )
            ),
            "the page calls it by its title"
        );
        assert!(!text(&rt, "local:persona-notes"));
    }
}

/// The person saves the picked persona again while the list is open. The
/// buttons are for the new version then, and a press made for the earlier
/// one sends nothing.
#[test]
fn a_press_for_an_earlier_version_of_a_persona_changes_nothing() {
    let choices = Rc::new(RefCell::new(private_choices(&["a1"])));
    let (mut rt, _, calls) = window_over(&choices, &["a1"]);
    press(&mut rt, PERSONA);
    key(&mut rt, Key::Text("desk".into()));
    rt.update(|s, _| {
        let mut gate = Gate::default();
        gate.set_active(
            s.windows.number(s.windows.first_id()),
            true,
            crate::gate::now(s),
        );
        *s.windows.first_mut().gate = gate;
    });
    rt.frame(1.);
    crate::gate::take_attempted();
    let shown = |s: &App| match &opened(s, crate::state::FIRST).unwrap().page {
        Page::Persona(browser) => draw::picked_id(browser),
        _ => panic!("the picker is open"),
    };
    let before = shown(&rt.state);
    assert!(before.ends_with(&"a1".repeat(32)), "{before}");
    *choices.borrow_mut() = private_choices(&["a1", "b2"]);
    rt.update(|s, _| crate::source::persona_list::scene(s, private_versions(&["a1", "b2"])));
    for _ in 0..40 {
        if shown(&rt.state).ends_with(&"b2".repeat(32)) {
            break;
        }
        rt.frame(0.);
    }
    assert!(shown(&rt.state).ends_with(&"b2".repeat(32)));
    // A press that still holds what was drawn before stops at once.
    rt.update(move |s, tx| {
        let drawn = drawn(s, s.windows.first_id(), &before);
        change_persona(s, Apply::Now, &before, drawn.as_ref(), false, tx);
        assert!(crate::gate::take_attempted().is_empty());
    });
    // One on the button that has just changed is too early to count.
    press(&mut rt, draw::apply_key(Apply::Now));
    assert_eq!(crate::gate::take_attempted().len(), 1);
    assert!(sent(&calls, Op::CoreAgentSetPersona).is_empty());

    rt.frame(1.);
    press(&mut rt, draw::apply_key(Apply::Now));
    let changes = sent(&calls, Op::CoreAgentSetPersona);
    assert_eq!(changes.len(), 1);
    assert_eq!(
        changes[0]["persona"],
        json!({"package": "local:persona-notes", "version": "b2".repeat(32)})
    );
}
