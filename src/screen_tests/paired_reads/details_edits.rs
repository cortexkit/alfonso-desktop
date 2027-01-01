//! The Purpose and Persona rows of an Alfonso held on a paired computer.
//! While that computer offers its personas and both changes, the rows keep
//! the editors an Alfonso on this computer has: its personas are read from
//! there, and Save or a persona change goes there once, through the input
//! gate, named for that computer. A computer known not to offer them gets
//! the rows' old words instead. An edit opened for one computer never goes
//! to another: when the Alfonso is shown from anywhere else, the editor goes
//! back to the rows, a press held through that sends nothing, and an answer
//! from the computer it left lands nowhere. Nothing is read or changed on
//! this computer, even while no link to the holder can be named.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Mods};

use super::details::enabled;
use super::*;
use crate::dialog::details;
use crate::screen_tests::{click, let_go, press_and_hold, rect_of, settle};

const SET_PURPOSE: &str = "agent.set_purpose";
const SET_PERSONA: &str = "agent.set_persona";
const CHOICES: &str = "agent.persona_choices";
/// What a press asks to do, and which the gate's record names.
const EDITS: [&str; 2] = [SET_PURPOSE, SET_PERSONA];
/// Every operation the two rows need from the holder.
const OFFERS: [Op; 3] = [
    Op::CoreAgentPersonaChoices,
    Op::CoreAgentSetPurpose,
    Op::CoreAgentSetPersona,
];
/// The words typed, with the spaces Prefrontal trims when it stores them.
const TYPED: &str = " Triage new GitHub issues for this project. ";
const STORED: &str = "Triage new GitHub issues for this project.";
/// The catalog persona of Prefrontal's pinned list, which the Alfonso
/// doesn't use yet.
const PERSONA: &str = "@example/persona";
const CHANGE_NOW: &str = "details-change-now";
const THERE: &str = "Change this on Workshop";
const INSTRUCTIONS: &str = "details-change-instructions";
const INSTRUCTIONS_FIELD: &str = "fonso-instructions-text";
const SAVE_INSTRUCTIONS: &str = "fonso-instructions-save";
const RETRY_INSTRUCTIONS: &str = "fonso-instructions-try-again";

/// Prefrontal's pinned list of personas named `case`.
fn choices(case: &str) -> Value {
    let text = match case {
        "local" => include_str!("../../../fixtures/agent-persona-v1/choices-local.json"),
        _ => include_str!("../../../fixtures/agent-persona-v1/choices-builtin.json"),
    };
    json_of(text)["reply"].clone()
}

/// A paired computer that holds `agent`, answers what its details read with
/// the pinned samples, lists the personas of `list` and takes both changes
/// as Prefrontal's samples answer; its catalog shares `offers` when given.
fn holder(agent: &str, list: &str, offers: Option<&[Op]>) -> Arc<Recorder> {
    let recorder = computer(&[agent]);
    let made_of = json_of(include_str!(
        "../../../fixtures/agent-configuration-v1.5/samples.json"
    ))["fresh"]["reply"]
        .clone();
    recorder
        .reply("agent.configuration", bytes(&made_of))
        .reply(CHOICES, bytes(&choices(list)))
        .reply(
            SET_PURPOSE,
            bytes(&json!({"result": {"agent_id": agent, "purpose": STORED}})),
        )
        .reply(
            SET_PERSONA,
            bytes(&json!({"result": {"agent_id": agent, "persona": PERSONA, "plan_sent": false}})),
        );
    if let Some(offers) = offers {
        recorder.offer(offers);
    }
    recorder
}

/// The window with the focused Alfonso held on the workshop, among
/// `computers`, its details open once the workshop's details of it came.
fn open_on(computers: &[(&str, &str, Option<&Arc<Recorder>>)]) -> Paired {
    let mut w = window_with(|s, agent| {
        place_elsewhere(s, agent, computers, (WORKSHOP_BOX, "Workshop"));
    });
    let agent = w.agent.clone();
    w.until("the workshop's details", |rt| {
        rt.state.data.details.by_agent.contains_key(&agent)
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w.rt.update(|s, tx| details::open(s, &agent, tx));
    w.until("the details", |rt| drawn(rt, "on Workshop"));
    w
}

/// Whether the window holds the workshop's offers for its current link.
fn offers_known(rt: &Runtime<App>) -> bool {
    let data = &rt.state.data;
    data.computer_bindings
        .get(WORKSHOP)
        .and_then(|link| data.details_actions.offers.catalog(WORKSHOP, link))
        .is_some_and(|catalog| catalog.generation().is_some())
}

fn writes(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (asked.write && asked.method == method).then_some(asked.params))
        .collect()
}

fn reads(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (!asked.write && asked.method == method).then_some(asked.params))
        .collect()
}

/// A click in the middle of the control `key`, and frames after it.
fn press(w: &mut Paired, key: &str) {
    let rect = rect_of(&w.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(&mut w.rt, rect);
    settle(&mut w.rt, 2);
}

/// The keyboard on the control `key`, then Return.
fn key_press(w: &mut Paired, key: &'static str) {
    w.rt.update(move |_, tx| tx.focus(key, true));
    settle(&mut w.rt, 2);
    enter(w);
}

fn enter(w: &mut Paired) {
    w.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut w.rt, 2);
}

/// Return in the purpose's field, which takes the keyboard first.
fn return_in_field(w: &mut Paired) {
    w.rt.update(|_, tx| tx.focus(details::PURPOSE_FIELD, true));
    settle(&mut w.rt, 2);
    enter(w);
}

fn type_words(w: &mut Paired, words: &str) {
    let words = words.to_owned();
    w.rt.update(move |s, _| details::type_for_test(s, crate::state::FIRST, &words));
    settle(&mut w.rt, 2);
}

/// Nothing about the Alfonso's purpose or persona was asked of this
/// computer, and no press asked the gate for either change.
fn nothing_here(w: &Paired) {
    for asked in w.here.asked() {
        assert!(
            ![CHOICES, SET_PURPOSE, SET_PERSONA].contains(&asked.method.as_str()),
            "{} was asked of this computer",
            asked.method
        );
    }
}

/// The changes the gate let through since the last call, by kind and
/// target.
fn authorized() -> Vec<(&'static str, String)> {
    crate::gate::take_authorized()
        .into_iter()
        .filter(|operation| EDITS.contains(&operation.kind))
        .map(|operation| (operation.kind, operation.target))
        .collect()
}

/// The changes any press asked the gate for since the last call.
fn attempted() -> Vec<&'static str> {
    crate::gate::take_attempted()
        .into_iter()
        .map(|operation| operation.kind)
        .filter(|kind| EDITS.contains(kind))
        .collect()
}

#[test]
fn waiting_controls_keep_about_edits_in_place() {
    let agent = focus_agent();
    for (name, method) in [
        ("Purpose / Save", SET_PURPOSE),
        ("Persona / Change now", SET_PERSONA),
    ] {
        let workshop = holder(&agent, "local", Some(&OFFERS));
        let mut w = open_on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
        w.until("the workshop's offers", offers_known);
        w.idle();
        let key = if method == SET_PURPOSE {
            key_press(&mut w, details::PURPOSE_CHANGE);
            w.until("the purpose's field", |rt| {
                rect_of(rt, details::PURPOSE_FIELD).is_some()
            });
            type_words(&mut w, TYPED);
            details::PURPOSE_SAVE
        } else {
            press(&mut w, details::PERSONA);
            w.until("the workshop's list", |rt| drawn(rt, PERSONA));
            press(&mut w, "details-persona-choice-1");
            CHANGE_NOW
        };
        w.until("the editor's action", |rt| enabled(rt, key) == Some(true));
        let resume = crate::test_support::waiting::hold_reply(&workshop, method);
        w.rt.update(|_, tx| crate::ui::focus(tx, key));
        settle(&mut w.rt, 3);
        let seen = crate::test_support::waiting::observe(
            &mut w.rt,
            key,
            |_| writes(&workshop, method).len() == 1,
            |_| resume(),
            |rt| workshop.answered(method) == 1 && rect_of(rt, key).is_none(),
        );
        assert!(
            seen.while_waiting().is_empty(),
            "{name}: {:#?}",
            seen.while_waiting(),
        );
        assert!(
            seen.waits_with_focus(),
            "{name}: {:?}",
            seen.focus_problem()
        );
    }
}

/// The bug this guards: the rows said "Change this on Workshop" whatever
/// the workshop offered. While it offers both changes and its personas,
/// both rows have their Change… instead, and Save sends the words as typed
/// to the workshop alone, once, named for it; Prefrontal's answer shows.
#[test]
fn a_purpose_change_goes_once_to_the_holder_that_offers_it() {
    let agent = focus_agent();
    let workshop = holder(&agent, "local", Some(&OFFERS));
    let mut w = open_on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
    w.until("the workshop's offers", offers_known);
    w.idle();
    assert_eq!(
        enabled(&w.rt, details::PURPOSE_CHANGE),
        Some(true),
        "Change… on the Purpose row"
    );
    assert_eq!(
        enabled(&w.rt, details::PERSONA),
        Some(true),
        "Change… on the Persona row"
    );
    assert!(!drawn(&w.rt, THERE));
    authorized();
    attempted();

    // The keyboard opens the editor; the pointer saves.
    key_press(&mut w, details::PURPOSE_CHANGE);
    w.until("the purpose's field", |rt| {
        rect_of(rt, details::PURPOSE_FIELD).is_some()
    });
    type_words(&mut w, TYPED);
    press(&mut w, details::PURPOSE_SAVE);
    w.until("the workshop's answer", |rt| {
        workshop.answered(SET_PURPOSE) == 1
            && rect_of(rt, details::PURPOSE_FIELD).is_none()
            && drawn(rt, STORED)
    });
    w.idle();

    assert_eq!(
        writes(&workshop, SET_PURPOSE),
        [json!({"agent_id": agent, "purpose": TYPED})],
        "the words as typed reach the workshop once"
    );
    let pressed = authorized();
    assert_eq!(pressed.len(), 1, "one press, one change: {pressed:?}");
    assert_eq!(pressed[0].0, SET_PURPOSE);
    assert!(
        pressed[0].1.contains(WORKSHOP),
        "the press names the computer it goes to: {}",
        pressed[0].1
    );
    assert_eq!(
        w.rt.state.data.details.by_agent[&agent].purpose.as_deref(),
        Some(STORED)
    );
    nothing_here(&w);
}

/// Return in the field saves too; a refusal says why under it, keeps the
/// words, and nothing is sent again until another press.
#[test]
fn a_refused_purpose_says_why_and_is_not_sent_again() {
    let agent = focus_agent();
    let workshop = holder(&agent, "local", Some(&OFFERS));
    workshop.replace_with_refusal(
        SET_PURPOSE,
        json!({}),
        br#"{"code":"agent_not_found","message":"No such agent."}"#,
    );
    let mut w = open_on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
    w.until("Change… on the Purpose row", |rt| {
        enabled(rt, details::PURPOSE_CHANGE) == Some(true)
    });
    press(&mut w, details::PURPOSE_CHANGE);
    w.until("the purpose's field", |rt| {
        rect_of(rt, details::PURPOSE_FIELD).is_some()
    });
    type_words(&mut w, TYPED);
    authorized();
    return_in_field(&mut w);
    w.until("the refusal", |rt| drawn(rt, "This Fonso can’t be found."));
    w.idle();
    assert_eq!(writes(&workshop, SET_PURPOSE).len(), 1);
    assert_eq!(authorized().len(), 1);
    assert!(rect_of(&w.rt, details::PURPOSE_FIELD).is_some());
    assert_eq!(w.rt.state.data.details.by_agent[&agent].purpose, None);
    nothing_here(&w);
}

/// The personas are read from the workshop as soon as it offers them and
/// their change; one press on a persona's Change now sends it there once,
/// named for the workshop, and the details show it after its answer.
#[test]
fn a_persona_is_listed_and_changed_on_the_holder_once() {
    let agent = focus_agent();
    let workshop = holder(&agent, "local", Some(&OFFERS));
    let mut w = open_on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
    w.until("the workshop's personas", |rt| {
        enabled(rt, details::PERSONA) == Some(true) && workshop.answered(CHOICES) == 1
    });
    assert_eq!(reads(&workshop, CHOICES), [json!({"agentId": agent})]);
    press(&mut w, details::PERSONA);
    w.until("the workshop's personas listed", |rt| drawn(rt, PERSONA));
    assert!(!drawn(&w.rt, "ON THIS COMPUTER"));
    assert!(drawn(&w.rt, "ON WORKSHOP"));
    press(&mut w, "details-persona-choice-1");
    w.until("Change now", |rt| enabled(rt, CHANGE_NOW) == Some(true));
    // The change confirms the choice. Only a later details read can say
    // that the runner is using it.
    let mut details = naming_a_model(
        json_of(include_str!(
            "../../../fixtures/agent-details-v2/broca-work.json"
        ))["reply"]
            .clone(),
    );
    details["result"]["persona"] = choices("local")["result"]["choices"][1].clone();
    workshop.replace_reply_when("agent.details", json!({}), &bytes(&details));
    let resume = workshop.pause_reply("agent.details");
    authorized();
    // The keyboard presses Change now.
    key_press(&mut w, CHANGE_NOW);
    w.until("the workshop's answer", |rt| {
        workshop.answered(SET_PERSONA) == 1 && rect_of(rt, details::SEARCH).is_none()
    });
    let waiting = &w.rt.state.data.details.by_agent[&agent];
    assert!(waiting.persona.is_none());
    assert_eq!(
        waiting.persona_pending.as_ref().map(|p| p.id.as_str()),
        Some(PERSONA)
    );
    resume.send(()).unwrap();
    w.until("the workshop confirms the active persona", |rt| {
        let current = &rt.state.data.details.by_agent[&agent];
        current.persona.is_some() && current.persona_pending.is_none()
    });
    w.idle();
    assert_eq!(
        writes(&workshop, SET_PERSONA),
        [json!({"agent_id": agent, "apply": "now", "persona": PERSONA})]
    );
    let pressed = authorized();
    assert_eq!(pressed.len(), 1, "{pressed:?}");
    assert_eq!(pressed[0].0, SET_PERSONA);
    assert!(pressed[0].1.contains(WORKSHOP), "{}", pressed[0].1);
    let persona = w.rt.state.data.details.by_agent[&agent].persona.clone();
    assert_eq!(persona.map(|persona| persona.id).as_deref(), Some(PERSONA));
    // Read once more after the change, as for an Alfonso on this computer,
    // so the list marks the persona now in use; from the workshop again.
    w.until("the personas read again", |_| {
        workshop.answered(CHOICES) == 2
    });
    assert_eq!(reads(&workshop, CHOICES).len(), 2);
    nothing_here(&w);
}

fn authoring_workshop(agent: &str, atomic: bool) -> (Arc<Recorder>, Value) {
    let mut offers = OFFERS.to_vec();
    offers.extend([
        Op::CorePersonaRead,
        Op::CorePersonaList,
        Op::CorePersonaRequestStatus,
        Op::CorePersonaSave,
    ]);
    if atomic {
        offers.push(Op::CorePersonaSaveForAgent);
    }
    let workshop = holder(agent, "local", Some(&offers));
    let samples = json_of(include_str!(
        "../../../fixtures/persona-authoring-v1.7/save-for-agent.json"
    ));
    let samples = &samples["samples"];
    let copy = &samples["copy-catalog-persona"];
    let p = &copy["request"]["params"];
    let mut details = naming_a_model(
        json_of(include_str!(
            "../../../fixtures/agent-details-v2/broca-work.json"
        ))["reply"]
            .clone(),
    );
    details["result"]["persona"] = json!({
        "id": p["from"]["name"], "title": "Assistant",
        "source": {"kind": "catalog", "package": p["from"]["name"], "version": p["from"]["version"]},
    });
    workshop.replace_reply_when("agent.details", json!({}), &bytes(&details));
    workshop.reply("persona.read", bytes(&json!({"result": {
        "name": p["from"]["name"], "version": p["from"]["version"], "title": "Assistant",
        "body": p["body"], "requires": p["requires"], "summary": p["summary"], "prompt": "Before",
    }})));
    workshop.reply(
        "persona.list",
        bytes(&samples["list-after-refusal"]["reply"]),
    );
    (workshop, copy["reply"].clone())
}

fn edit_instructions(w: &mut Paired) {
    let agent = w.agent.clone();
    w.rt.update(|s, _| {
        s.model
            .agents
            .iter_mut()
            .find(|one| one.id == agent)
            .unwrap()
            .name = "Mira".into();
        super::live_sample_fleet(s);
    });
    w.until("the instructions button offered by the workshop", |rt| {
        enabled(rt, INSTRUCTIONS) == Some(true)
    });
    key_press(w, INSTRUCTIONS);
    w.until("the text from the workshop", |rt| {
        rect_of(rt, INSTRUCTIONS_FIELD).is_some()
    });
    w.rt.update(|_, tx| tx.focus(INSTRUCTIONS_FIELD, true));
    settle(&mut w.rt, 2);
    w.rt.paste_content(rune::ClipboardContent::new("After"));
    w.until("Save for the Fonso enabled", |rt| {
        enabled(rt, SAVE_INSTRUCTIONS) == Some(true)
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
}

#[test]
fn persona_for_fonso_fallback_retries_only_the_assignment() {
    let agent = focus_agent();
    let (workshop, copy) = authoring_workshop(&agent, false);
    let name = "local:persona-assistant-for-mira";
    let digest = &copy["result"]["digest"];
    workshop.reply(
        "persona.save",
        bytes(&json!({"result": {"name": name, "digest": digest, "version": 1}})),
    );
    workshop.replace_with_refusal(
        SET_PERSONA,
        json!({}),
        br#"{"code":"agent_not_head","message":"The assignment was refused."}"#,
    );
    let mut w = open_on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
    edit_instructions(&mut w);
    crate::gate::take_authorized();
    key_press(&mut w, SAVE_INSTRUCTIONS);
    w.until("the copy was saved without being given", |rt| {
        enabled(rt, RETRY_INSTRUCTIONS) == Some(true)
    });
    let saved = writes(&workshop, "persona.save");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["slug"], "assistant-for-mira");
    let requested = json!({"agent_id": agent, "apply": "next_refresh", "persona": {"package": name, "version": digest}});
    assert_eq!(
        writes(&workshop, SET_PERSONA),
        std::slice::from_ref(&requested)
    );
    let pressed = crate::gate::take_authorized();
    assert_eq!(pressed.len(), 1);
    assert_eq!(pressed[0].kind, "persona.save_for_agent");
    assert!(pressed[0].target.contains(WORKSHOP));
    workshop.replace_reply_when(
        SET_PERSONA,
        json!({}),
        &bytes(&json!({"result": {
            "agent_id": agent, "persona": requested["persona"], "plan_sent": false,
        }})),
    );
    key_press(&mut w, RETRY_INSTRUCTIONS);
    w.until("back on About", |rt| rect_of(rt, INSTRUCTIONS).is_some());
    assert_eq!(
        writes(&workshop, SET_PERSONA),
        [requested.clone(), requested]
    );
    assert_eq!(writes(&workshop, "persona.save"), saved);
    assert!(writes(&workshop, "persona.save_for_agent").is_empty());
    assert_eq!(
        authorized().iter().map(|one| one.0).collect::<Vec<_>>(),
        [SET_PERSONA]
    );
}

#[test]
fn persona_for_fonso_looks_up_the_exact_atomic_save_without_sending_again() {
    let agent = focus_agent();
    let (workshop, mut copy) = authoring_workshop(&agent, true);
    let name = "local:persona-assistant-for-mira";
    copy["result"]["name"] = json!(name);
    copy["result"]["agent"]["agent_id"] = json!(agent);
    copy["result"]["agent"]["persona"]["package"] = json!(name);
    workshop.reply("persona.save_for_agent", b"{}".to_vec());
    workshop.reply(
        "persona.request_status",
        bytes(&json!({"result": {
            "state": "done", "reply": copy["result"],
        }})),
    );
    let mut w = open_on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
    edit_instructions(&mut w);
    key_press(&mut w, SAVE_INSTRUCTIONS);
    w.until("the receipt and return to About", |rt| {
        workshop.answered("persona.request_status") == 1 && rect_of(rt, INSTRUCTIONS).is_some()
    });
    let saved = writes(&workshop, "persona.save_for_agent");
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0]["agent_id"], agent);
    assert_eq!(saved[0]["apply"], "next_refresh");
    assert_eq!(
        reads(&workshop, "persona.request_status"),
        [json!({
            "operation": "persona.save_for_agent", "params": saved[0],
        })]
    );
    assert!(writes(&workshop, "persona.save").is_empty());
    assert!(writes(&workshop, SET_PERSONA).is_empty());
}

#[test]
fn persona_for_fonso_keeps_the_receipt_lookup_after_discarding_the_draft() {
    let agent = focus_agent();
    let (workshop, mut copy) = authoring_workshop(&agent, true);
    let name = "local:persona-assistant-for-mira";
    copy["result"]["name"] = json!(name);
    copy["result"]["agent"]["agent_id"] = json!(agent);
    copy["result"]["agent"]["persona"]["package"] = json!(name);
    workshop.reply("persona.save_for_agent", b"{}".to_vec());
    workshop.reply(
        "persona.request_status",
        bytes(&json!({"result": {"state": "not_recorded"}})),
    );
    let mut w = open_on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
    edit_instructions(&mut w);
    key_press(&mut w, SAVE_INSTRUCTIONS);
    w.until("uncertain save", |rt| {
        enabled(rt, "fonso-instructions-check-again") == Some(true)
    });
    w.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    w.until("the unsaved changes question", |rt| {
        rect_of(rt, "discard-discard").is_some()
    });
    key_press(&mut w, "discard-discard");
    w.until("back on About", |rt| rect_of(rt, INSTRUCTIONS).is_some());
    workshop.replace_reply_when(
        "persona.request_status",
        json!({}),
        &bytes(&json!({"result": {
            "state": "done", "reply": copy["result"],
        }})),
    );
    key_press(&mut w, INSTRUCTIONS);
    w.until("the recovered receipt", |rt| {
        workshop.answered("persona.request_status") == 2 && rect_of(rt, INSTRUCTIONS).is_some()
    });
    let status = reads(&workshop, "persona.request_status");
    assert_eq!(status.len(), 2);
    assert_eq!(status[0], status[1]);
    assert_eq!(writes(&workshop, "persona.save_for_agent").len(), 1);
}

/// A workshop whose catalog leaves out a change, or the personas the
/// Persona row needs before its change, gets the rows' old words: no
/// Change…, nothing for the arrows to reach, and nothing read or sent on
/// either computer. The row that has all it needs keeps its Change….
#[test]
fn an_omitted_operation_says_where_the_change_is_made_and_nothing_is_asked() {
    use Op::*;
    let cases: [(&[Op], bool, bool); 4] = [
        (&[CoreAgentDetails], false, false),
        (&[CoreAgentSetPurpose, CoreAgentSetPersona], true, false),
        (&[CoreAgentPersonaChoices, CoreAgentSetPurpose], true, false),
        (&[CoreAgentPersonaChoices, CoreAgentSetPersona], false, true),
    ];
    for (offers, purpose, persona) in cases {
        let agent = focus_agent();
        let workshop = holder(&agent, "local", Some(offers));
        let mut w = open_on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
        let case = format!("{offers:?}");
        w.until(&format!("{case}: the old words"), |rt| {
            rect_of(rt, "details-purpose-there").is_some() != purpose
                && rect_of(rt, "details-persona-there").is_some() != persona
        });
        w.idle();
        for (key, there, shown) in [
            (details::PURPOSE_CHANGE, "details-purpose-there", purpose),
            (details::PERSONA, "details-persona-there", persona),
        ] {
            assert_eq!(enabled(&w.rt, key), shown.then_some(true), "{case}: {key}");
            assert_eq!(rect_of(&w.rt, there).is_some(), !shown, "{case}: {there}");
        }
        assert!(drawn(&w.rt, THERE), "{case}");
        // The arrows walk the rows' controls and never stop on one that
        // isn't drawn.
        w.rt.update(|_, tx| tx.focus(details::RENAME, true));
        settle(&mut w.rt, 2);
        for _ in 0..12 {
            w.rt.key(KeyEvent {
                key: Key::Down,
                mods: Mods::default(),
            });
            settle(&mut w.rt, 1);
            let focused =
                w.rt.elements()
                    .into_iter()
                    .find(|node| node.focused && !node.exiting)
                    .and_then(|node| node.key);
            if let Some(key) = focused.as_deref() {
                assert!(
                    (key != details::PURPOSE_CHANGE || purpose)
                        && (key != details::PERSONA || persona),
                    "{case}: the arrows reached {key}"
                );
            }
        }
        // The personas are read only for the row that can change one.
        if persona {
            w.until(&format!("{case}: the personas"), |_| {
                workshop.answered(CHOICES) == 1
            });
        }
        assert_eq!(
            reads(&workshop, CHOICES).len(),
            usize::from(persona),
            "{case}"
        );
        for method in EDITS {
            assert_eq!(writes(&workshop, method), Vec::<Value>::new(), "{case}");
        }
        nothing_here(&w);
    }
}

/// The workshop and the shed, both offering both rows' operations, the shed
/// listing only the built-in persona.
fn two_holders(agent: &str) -> (Arc<Recorder>, Arc<Recorder>) {
    (
        holder(agent, "local", Some(&OFFERS)),
        holder(agent, "builtin", Some(&OFFERS)),
    )
}

/// A Save held down while the Alfonso moves to the shed sends nothing to
/// either computer and asks the gate for nothing: the editor, made for the
/// workshop, goes back to the rows. The workshop's personas are forgotten
/// and the shed's read instead, and a fresh edit goes to the shed alone,
/// once, named for it.
#[test]
fn an_edit_held_through_a_move_sends_nothing_and_a_fresh_one_goes_to_the_new_holder() {
    let agent = focus_agent();
    let (workshop, shed) = two_holders(&agent);
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    let mut w = open_on(&computers);
    w.until("the workshop's personas", |rt| {
        enabled(rt, details::PURPOSE_CHANGE) == Some(true) && workshop.answered(CHOICES) == 1
    });
    press(&mut w, details::PURPOSE_CHANGE);
    w.until("the purpose's field", |rt| {
        rect_of(rt, details::PURPOSE_FIELD).is_some()
    });
    type_words(&mut w, TYPED);
    let save = rect_of(&w.rt, details::PURPOSE_SAVE).expect("Save is drawn");
    authorized();
    attempted();
    press_and_hold(&mut w.rt, save);
    w.hold_elsewhere(&agent, &computers, (SHED_BOX, "Shed"));
    w.until("the editor back at the rows, read from the shed", |rt| {
        drawn(rt, "on Shed") && rect_of(rt, details::PURPOSE_FIELD).is_none()
    });
    let_go(&mut w.rt, save);
    w.idle();
    for (computer, link) in [("the workshop", &workshop), ("the shed", &shed)] {
        assert!(writes(link, SET_PURPOSE).is_empty(), "{computer}");
    }
    assert_eq!(
        attempted(),
        Vec::<&str>::new(),
        "the held press asked the gate"
    );

    w.until("the shed's personas", |rt| {
        enabled(rt, details::PERSONA) == Some(true) && shed.answered(CHOICES) == 1
    });
    press(&mut w, details::PERSONA);
    w.until("the shed's list", |rt| drawn(rt, "SWE head"));
    assert!(!drawn(&w.rt, PERSONA), "the workshop's list still shows");
    w.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut w.rt, 2);

    w.until("Change… on the Purpose row", |rt| {
        enabled(rt, details::PURPOSE_CHANGE) == Some(true)
    });
    press(&mut w, details::PURPOSE_CHANGE);
    w.until("the purpose's field", |rt| {
        rect_of(rt, details::PURPOSE_FIELD).is_some()
    });
    type_words(&mut w, TYPED);
    return_in_field(&mut w);
    w.until("the shed's answer", |rt| {
        shed.answered(SET_PURPOSE) == 1 && rect_of(rt, details::PURPOSE_FIELD).is_none()
    });
    w.idle();
    assert_eq!(
        writes(&shed, SET_PURPOSE),
        [json!({"agent_id": agent, "purpose": TYPED})]
    );
    assert!(writes(&workshop, SET_PURPOSE).is_empty());
    let pressed = authorized();
    assert_eq!(pressed.len(), 1, "{pressed:?}");
    assert!(pressed[0].1.contains(SHED), "{}", pressed[0].1);
    assert_eq!(reads(&workshop, CHOICES).len(), 1);
    nothing_here(&w);
}

/// A persona change the workshop answers only after the Alfonso moved to
/// the shed lands nowhere: the details read from the shed keep what the
/// shed says, and nothing is sent to the shed.
#[test]
fn a_persona_answer_from_the_computer_it_left_changes_nothing() {
    let agent = focus_agent();
    let (workshop, shed) = two_holders(&agent);
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    let mut w = open_on(&computers);
    w.until("the workshop's personas", |rt| {
        enabled(rt, details::PERSONA) == Some(true) && workshop.answered(CHOICES) == 1
    });
    press(&mut w, details::PERSONA);
    w.until("the workshop's list", |rt| drawn(rt, PERSONA));
    press(&mut w, "details-persona-choice-1");
    w.until("Change now", |rt| enabled(rt, CHANGE_NOW) == Some(true));
    let resume = workshop.pause_reply(SET_PERSONA);
    press(&mut w, CHANGE_NOW);
    w.until("the change on the workshop", |_| {
        writes(&workshop, SET_PERSONA).len() == 1
    });
    w.hold_elsewhere(&agent, &computers, (SHED_BOX, "Shed"));
    w.until("the shed's details", |rt| {
        drawn(rt, "on Shed")
            && rect_of(rt, details::SEARCH).is_none()
            && rt.state.data.details.by_agent.contains_key(&agent)
    });
    resume.send(()).unwrap();
    w.until("the workshop's late answer", |_| {
        workshop.answered(SET_PERSONA) == 1
    });
    w.idle();
    assert_eq!(
        w.rt.state.data.details.by_agent[&agent].persona, None,
        "the workshop's answer replaced what the shed says"
    );
    assert!(writes(&shed, SET_PERSONA).is_empty());
    w.until("the shed's personas", |rt| {
        enabled(rt, details::PERSONA) == Some(true) && shed.answered(CHOICES) == 1
    });
    nothing_here(&w);
}

/// A window a script drives may open both editors, which send nothing, but
/// neither Save nor a persona change reaches either computer.
#[test]
fn a_look_only_window_sends_no_edit() {
    let agent = focus_agent();
    let workshop = holder(&agent, "local", Some(&OFFERS));
    let mut w = open_on(&[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))]);
    w.rt.update(|s, _| s.windows.first_mut().gate.look_only());
    w.until("the workshop's personas", |rt| {
        enabled(rt, details::PURPOSE_CHANGE) == Some(true) && workshop.answered(CHOICES) == 1
    });
    press(&mut w, details::PURPOSE_CHANGE);
    w.until("the purpose's field", |rt| {
        rect_of(rt, details::PURPOSE_FIELD).is_some()
    });
    type_words(&mut w, TYPED);
    press(&mut w, details::PURPOSE_SAVE);
    return_in_field(&mut w);
    w.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    settle(&mut w.rt, 2);
    press(&mut w, details::PERSONA);
    w.until("the workshop's list", |rt| drawn(rt, PERSONA));
    press(&mut w, "details-persona-choice-1");
    if rect_of(&w.rt, CHANGE_NOW).is_some() {
        press(&mut w, CHANGE_NOW);
    }
    w.idle();
    for method in EDITS {
        assert!(writes(&workshop, method).is_empty(), "{method}");
    }
    assert_eq!(authorized(), Vec::<(&str, String)>::new());
    nothing_here(&w);
}

/// The Alfonso's place says another computer holds it, but no link to that
/// computer can be named, so it is read through this computer's binding.
/// Nothing on this computer stands in for the holder: an editor opened
/// while it was this computer's goes back to the rows and its held Save
/// sends nothing, both Change… can't be pressed, and the details opened
/// again read no personas here.
#[test]
fn with_no_link_to_the_holder_nothing_is_read_or_changed_here() {
    use alfonso_core::panes::details_dialog::shown_source::ShownSource;

    let local: Rc<RefCell<Vec<Op>>> = Rc::default();
    let recorded = local.clone();
    let mut w = window_with(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, _| {
            recorded.borrow_mut().push(op);
            Err(subc_client_rs::CallError::NotSent(
                std::io::Error::other("recorded here").into(),
            ))
        }));
    });
    let agent = w.agent.clone();
    let read = json_of(include_str!(
        "../../../fixtures/agent-details-v2/broca-work.json"
    ))["reply"]
        .clone();
    let (held, _) = alfonso_core::wire::details::details(&bytes(&read)).unwrap();
    let id = agent.clone();
    w.rt.update(move |s, tx| {
        s.data.details.by_agent.insert(id.clone(), held);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        details::open(s, &id, tx);
    });
    w.until("Change… on the Purpose row", |rt| {
        enabled(rt, details::PURPOSE_CHANGE) == Some(true)
    });
    press(&mut w, details::PURPOSE_CHANGE);
    w.until("the purpose's field", |rt| {
        rect_of(rt, details::PURPOSE_FIELD).is_some()
    });
    type_words(&mut w, TYPED);
    let save = rect_of(&w.rt, details::PURPOSE_SAVE).expect("Save is drawn");
    attempted();
    press_and_hold(&mut w.rt, save);
    let id = agent.clone();
    w.rt.update(move |s, _| {
        s.data
            .links
            .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], std::iter::empty());
        let place = crate::source::reach::tests::elsewhere(&id, WORKSHOP_BOX, "Workshop");
        s.data.places.by_agent.insert(id, place);
    });
    let before = local.borrow().len();
    w.until("the editor back at the rows", |rt| {
        rect_of(rt, details::PURPOSE_FIELD).is_none()
    });
    let_go(&mut w.rt, save);
    w.idle();
    let data = &w.rt.state.data;
    assert!(
        !data.elsewhere(&agent),
        "read through this computer's binding"
    );
    assert!(
        matches!(data.shown_source(&agent), ShownSource::Unavailable(_)),
        "{:?}",
        data.shown_source(&agent)
    );
    for key in [details::PURPOSE_CHANGE, details::PERSONA] {
        assert_eq!(enabled(&w.rt, key), Some(false), "{key}");
        press(&mut w, key);
    }
    assert!(rect_of(&w.rt, details::PURPOSE_FIELD).is_none());
    assert!(rect_of(&w.rt, details::SEARCH).is_none());

    // Opened again, with no personas read yet, the details read none here.
    w.rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    let id = agent.clone();
    w.rt.update(move |s, tx| details::open(s, &id, tx));
    w.until("the details again", |rt| {
        rect_of(rt, details::PURPOSE_CHANGE).is_some()
    });
    w.idle();
    let after: Vec<Op> = local.borrow()[before..].to_vec();
    for op in after {
        assert!(
            !matches!(
                op,
                Op::CoreAgentPersonaChoices | Op::CoreAgentSetPurpose | Op::CoreAgentSetPersona
            ),
            "{} went to this computer",
            op.name()
        );
    }
    assert_eq!(attempted(), Vec::<&str>::new());
    nothing_here(&w);
}
