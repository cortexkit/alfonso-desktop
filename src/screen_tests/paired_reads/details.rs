//! The details of an Alfonso held on a paired computer: they open as for one
//! on this computer, read what is that computer's from there and none of it
//! here, send a change only to that computer, once, through the input gate,
//! and draw no button for a change only that computer makes. When the
//! Alfonso moves while they are open, what the computer it left says never
//! lands, and what they show is read again from the one that holds it now.

use alfonso_core::gate::Gate;
use alfonso_core::panes::details_dialog::window::Part;
use alfonso_core::wire::Op;
use alfonso_core::wire::agent_configuration::Configuration;
use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::dialog::details;
use crate::panes::projects::{SampleHead, place_heads};

const CONFIGURATION: &str = "agent.configuration";
const SET_SUPERVISOR: &str = "agent.set_supervisor";
const CHOICES: &str = "route.head_choices";
const PLACE_CHANGE: &str = "details-place-change";
const HARNESS_MOVE: &str = "details-harness-move";
const MODEL_ROW: &str = "details-harness-model-";

fn sample(file: &str, case: &str) -> Value {
    json_of(file)[case]["reply"].clone()
}

fn made_of(case: &str) -> Value {
    sample(
        include_str!("../../../fixtures/agent-configuration-v1.5/samples.json"),
        case,
    )
}

fn decoded(case: &str) -> Configuration {
    alfonso_core::wire::agent_configuration::agent_configuration_reply(Ok(bytes(&made_of(case))))
        .expect("the pinned read decodes")
}

fn configuration(rt: &Runtime<App>, agent: &str) -> Option<Configuration> {
    rt.state
        .data
        .configurations
        .of(agent)
        .and_then(|held| held.read.clone())
}

/// Routing's list of `models`, each by Anthropic, none paid per use.
fn models(models: &[&str]) -> Vec<u8> {
    let models: Vec<_> = models
        .iter()
        .map(
            |model| json!({"provider": "anthropic", "model": model, "service_tiers": ["standard"]}),
        )
        .collect();
    bytes(
        &json!({"result": {"catalog_version": "41", "runner_module": "thalamus-harness",
        "models": models}}),
    )
}

/// The window with its focused Alfonso held on the workshop, once the
/// workshop's details of it have come.
fn on_workshop(workshop: &Arc<Recorder>) -> Paired {
    workshop.reply(CONFIGURATION, bytes(&made_of("fresh")));
    let mut w = window_with(|s, agent| {
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(workshop))],
            (WORKSHOP_BOX, "Workshop"),
        );
    });
    let agent = w.agent.clone();
    w.until("the workshop's details", |rt| {
        rt.state.data.details.by_agent.contains_key(&agent)
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    w
}

fn open(w: &mut Paired, computer: &str) {
    let agent = w.agent.clone();
    w.rt.update(|s, tx| {
        assert!(
            details::can_open(s, &agent),
            "the details of a Fonso on a paired computer can open"
        );
        details::open(s, &agent, tx);
    });
    let note = format!("on {computer}");
    w.until(&note, |rt| drawn(rt, &note));
}

fn has_key(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|node| !node.exiting && node.key.as_deref() == Some(key))
}

/// Whether the control `key` can be pressed; none when it isn't drawn.
pub(super) fn enabled(rt: &Runtime<App>, key: &str) -> Option<bool> {
    rt.elements()
        .into_iter()
        .find(|node| !node.exiting && node.key.as_deref() == Some(key))
        .map(|node| node.focusable)
}

fn press_key(w: &mut Paired, key: Key) {
    w.rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    crate::screen_tests::settle(&mut w.rt, 2);
}

/// The menu row that holds the keyboard, by its spoken label.
fn highlighted(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|node| node.focused && !node.exiting && node.role.starts_with("menuitem"))
        .and_then(|node| node.label)
}

fn writes(recorder: &Recorder, method: &str) -> Vec<Value> {
    recorder
        .asked()
        .into_iter()
        .filter_map(|asked| (asked.write && asked.method == method).then_some(asked.params))
        .collect()
}

/// Shows the page `part` of the open details.
fn turn_to(w: &mut Paired, part: Part) {
    w.rt.update(|s, tx| details::show_page(s, part, tx));
    crate::screen_tests::settle(&mut w.rt, 3);
}

#[test]
fn details_open_for_an_alfonso_on_a_paired_computer_and_read_it_from_there() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let mut w = on_workshop(&workshop);
    let mut reply = made_of("fresh");
    reply["result"]["alwaysOn"] = crate::dialog::persona_config::scenes::always_on_groups();
    let expected =
        alfonso_core::wire::agent_configuration::agent_configuration_reply(Ok(bytes(&reply)))
            .unwrap();
    workshop.replace_reply_when(CONFIGURATION, json!({}), &bytes(&reply));
    open(&mut w, "Workshop");

    w.until("the always-on tools read from the workshop", |rt| {
        configuration(rt, &agent).as_ref() == Some(&expected)
    });
    assert!(
        workshop
            .asked()
            .iter()
            .any(|asked| asked.method == CONFIGURATION && asked.names(&agent))
    );
    // Workshop hasn't reported whether it supports folder changes yet. Its
    // folders keep their place without telling the person to edit there
    // instead, and the reads checked below include those of this page.
    turn_to(&mut w, Part::Folders);
    assert!(has_key(&w.rt, "details-folders-row"));
    assert!(!has_key(&w.rt, "details-folders-there"));
    assert!(!has_key(&w.rt, "details-folder-pick"));
    assert!(!drawn(&w.rt, "Its folders are on Workshop."));
    turn_to(&mut w, Part::About);
    w.idle();
    assert_eq!(w.asked_here_about(&agent), Vec::<String>::new());
    // Workshop doesn't offer these actions. Check both links by method:
    // a folder or progress read need not name the Alfonso.
    let unavailable = [
        Op::AgentMove,
        Op::AgentMoves,
        Op::AgentMoveStatus,
        Op::AgentMoveAbort,
        Op::AgentArchiveTargets,
        Op::AgentArchive,
        Op::AgentArchiveStatus,
        Op::AgentArchiveWatch,
        Op::AgentArchiveCancel,
        Op::AgentDispose,
        Op::CoreAgentOpenWork,
        Op::ProjectsEnumerate,
        Op::ProjectResolve,
        Op::ProjectAddRoot,
        Op::ProjectRemoveRoot,
        // Its personas are read, and its purpose and persona changed, only
        // once the workshop offers them.
        Op::CoreAgentPersonaChoices,
        Op::CoreAgentSetPurpose,
        Op::CoreAgentSetPersona,
    ]
    .map(|op| op.name());
    for (computer, link) in [("this computer", &w.here), ("Workshop", &workshop)] {
        for asked in link.asked() {
            assert!(
                !unavailable.contains(&asked.method.as_str()),
                "Details sent {} to {computer}",
                asked.method
            );
        }
    }
    for method in [
        CONFIGURATION,
        Op::CoreAgentPersonaChoices.name(),
        Op::CorePersonaFlowsList.name(),
        Op::BasalFlowOverview.name(),
    ] {
        assert!(
            !w.here.asked().iter().any(|asked| asked.method == method),
            "{method} was asked of this computer"
        );
    }

    // A move, an archive and a retirement are the holder's paired actions,
    // and so are its purpose and persona changes: with no offers known from
    // the workshop, Move…, Archive…, Retire… and both Change… show and
    // can't be pressed, and nothing says the change is made there before
    // the workshop says it doesn't offer it.
    for key in [details::PURPOSE_CHANGE, details::PERSONA] {
        assert_eq!(
            enabled(&w.rt, key),
            Some(false),
            "{key} with no offers known from the workshop"
        );
    }
    assert!(has_key(&w.rt, "details-computer-move"));
    assert!(has_key(&w.rt, "details-archive"));
    assert!(has_key(&w.rt, details::RETIRE));
    let which = w.rt.state.windows.id_of(crate::state::FIRST);
    for action in [
        alfonso_core::panes::details_dialog::remote_actions::Action::OpenMove,
        alfonso_core::panes::details_dialog::remote_actions::Action::OpenArchive,
        alfonso_core::panes::details_dialog::remote_actions::Action::OpenRetire,
        alfonso_core::panes::details_dialog::remote_actions::Action::ChangePurpose,
        alfonso_core::panes::details_dialog::remote_actions::Action::ChangePersona,
    ] {
        assert_eq!(
            details::remote::control_in(
                &w.rt.state,
                which,
                action,
                &details::remote::Subject::default(),
            ),
            Some(
                alfonso_core::panes::details_dialog::elsewhere::Control::Button { enabled: false }
            ),
            "{action:?}"
        );
    }
    assert!(!drawn(&w.rt, "Change this on Workshop"));
    // Flows belong to Made of, not to a placeholder on Details.
    assert!(!has_key(&w.rt, "details-flows-row"));
    assert!(!has_key(&w.rt, "details-flows-there"));
    assert!(!drawn(
        &w.rt,
        "Workshop doesn\u{2019}t share this with this app yet."
    ));
    assert!(has_key(&w.rt, details::RENAME));
}

#[test]
fn details_identity_on_a_paired_fonso_shows_only_the_halves_the_hub_can_change() {
    use crate::screen_tests::{rect_of, settle};
    use alfonso_core::wire::avatars::StoredGenome;

    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let mut w = on_workshop(&workshop);
    open(&mut w, "Workshop");
    let press_change = |w: &mut Paired| {
        let rect = rect_of(&w.rt, details::RENAME).expect("the name row has a Change button");
        crate::screen_tests::click(&mut w.rt, rect);
        settle(&mut w.rt, 3);
    };
    w.rt.update(|s, _| {
        s.data.genomes.by_agent.remove(&agent);
    });
    press_change(&mut w);
    assert!(has_key(&w.rt, details::NAME));
    assert!(!has_key(&w.rt, "details-avatar-types"));
    w.rt.key(KeyEvent::from(Key::Escape));
    settle(&mut w.rt, 3);

    w.rt.update(|s, _| {
        let fingerprint = "workshop-avatar".to_owned();
        s.model
            .agents
            .iter_mut()
            .find(|row| row.id == agent)
            .unwrap()
            .creature = Some(fingerprint.clone());
        let kind = crate::creatures::AVATAR_KINDS[0];
        s.data.genomes.by_agent.insert(
            agent.clone(),
            (
                fingerprint,
                StoredGenome {
                    agent_id: agent.clone(),
                    genome: "33".repeat(16_384),
                    avatar_type: kind.wire.into(),
                    version: Some(kind.current_version),
                },
            ),
        );
    });
    press_change(&mut w);
    assert!(has_key(&w.rt, details::NAME));
    assert!(has_key(&w.rt, "details-avatar-types"));
}

#[test]
fn a_change_of_whom_it_reports_to_goes_once_to_the_holding_computer() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let set = sample(
        include_str!("../../../fixtures/agent-supervisor-app-v1/samples.json"),
        "set",
    );
    workshop.reply(SET_SUPERVISOR, bytes(&set));
    let mut w = on_workshop(&workshop);
    // A workspace head with a project head under it, and another
    // workspace head it may report to.
    let others: Vec<(String, String)> =
        w.rt.state
            .model
            .agents
            .iter()
            .filter(|other| other.id != agent)
            .take(2)
            .map(|other| (other.id.clone(), other.name.clone()))
            .collect();
    let (report, head) = (others[0].clone(), others[1].clone());
    let name = w.rt.state.agent(&agent).unwrap().name.clone();
    let tree = [
        SampleHead::workspace(&agent, &name, None),
        SampleHead::project(&report.0, &report.1, ("home-energy", "home-energy"), &agent),
        SampleHead::workspace(&head.0, &head.1, None),
    ];
    w.rt.update(move |s, _| place_heads(s, ("bakehouse", "Bakehouse"), &tree));
    open(&mut w, "Workshop");
    assert!(drawn(
        &w.rt,
        "For a change of whom it reports to, you verify it\u{2019}s you on Workshop, not on this computer."
    ));

    crate::gate::take_authorized();
    w.rt.update(|_, tx| tx.focus(PLACE_CHANGE, true));
    crate::screen_tests::settle(&mut w.rt, 2);
    press_key(&mut w, Key::Enter);
    for _ in 0..6 {
        if highlighted(&w.rt).as_deref() == Some(head.1.as_str()) {
            break;
        }
        press_key(&mut w, Key::Down);
    }
    assert_eq!(highlighted(&w.rt).as_deref(), Some(head.1.as_str()));
    press_key(&mut w, Key::Enter);
    w.until("the change on the workshop", |_| {
        workshop.answered(SET_SUPERVISOR) > 0
    });
    w.idle();

    let sent = writes(&workshop, SET_SUPERVISOR);
    assert_eq!(sent.len(), 1, "the change reaches the workshop once");
    assert_eq!(sent[0]["agent_id"], json!(agent));
    assert_eq!(sent[0]["supervisor_agent_id"], json!(head.0));
    assert!(
        !w.here
            .asked()
            .iter()
            .any(|asked| asked.method == SET_SUPERVISOR),
        "the change reached this computer"
    );
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one change");
    assert_eq!(authorized[0].kind, SET_SUPERVISOR);
    assert!(
        authorized[0].target.contains(WORKSHOP),
        "the press names the computer it goes to: {}",
        authorized[0].target
    );
}

#[test]
fn what_this_computer_answers_late_never_lands_after_the_alfonso_moved() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    workshop.reply(CONFIGURATION, bytes(&made_of("after_changes")));
    let mut w = window_with_recorder(|s, _, here| {
        here.reply(CONFIGURATION, bytes(&made_of("fresh")));
        s.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX)],
            [(WORKSHOP.to_owned(), Some(workshop.link()))],
        );
    });
    let here = w.here.clone();
    here.hold();
    w.rt.update(|s, tx| details::open(s, &agent, tx));
    w.until("this computer asked what it is made of", |_| {
        here.asked()
            .iter()
            .any(|asked| asked.method == CONFIGURATION && asked.names(&agent))
    });

    w.hold_elsewhere(
        &agent,
        &[(WORKSHOP, WORKSHOP_BOX, Some(&workshop))],
        (WORKSHOP_BOX, "Workshop"),
    );
    let moved = decoded("after_changes");
    assert_ne!(moved, decoded("fresh"));
    w.until("what the workshop says it is made of", |rt| {
        configuration(rt, &agent).as_ref() == Some(&moved)
    });
    here.answer();
    for _ in 0..5 {
        w.idle();
    }
    assert_eq!(
        configuration(&w.rt, &agent).as_ref(),
        Some(&moved),
        "this computer's late answer replaced the workshop's"
    );
}

#[test]
fn a_queued_status_from_a_closed_details_watch_cannot_clear_the_next_move() {
    use crate::source::agent_dialogs::switch;
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let mut w = on_workshop(&workshop);
    open(&mut w, "Workshop");
    w.until("first move watch", |rt| {
        rt.state.data.moves.watching(&agent)
    });
    let old_watch = w.rt.state.data.moves.watch_id(&agent).unwrap().clone();
    let mut previous = None;
    w.rt.update(|s, tx| {
        previous = s.live.as_ref().unwrap().reach(&mut s.data, &agent);
        s.close_dialog(tx.window_key());
    });
    let previous = previous.unwrap();
    w.until("move watch stopped", |rt| {
        !rt.state.data.moves.watching(&agent)
    });
    open(&mut w, "Workshop");
    w.until("new move watch", |rt| rt.state.data.moves.watching(&agent));
    let sample = json_of(include_str!(
        "../../../fixtures/harness-switch-app-v1/status-check.json"
    ));
    let running = serde_json::from_value(sample["replies"][0]["switch"].clone()).unwrap();
    w.rt.update(|s, _| {
        let current = s.live.as_ref().unwrap().reach(&mut s.data, &agent).unwrap();
        assert!(previous.current(&s.data), "same computer and link");
        let watch = s.data.moves.watch_id(&agent).unwrap().clone();
        assert!(!std::sync::Arc::ptr_eq(&watch, &old_watch));
        switch::apply_notice(&mut s.data, &current, &watch, Some(running), 0);
        assert!(s.data.moves.record(&agent).is_some());
        switch::apply_notice(&mut s.data, &previous, &old_watch, None, 0);
        assert!(
            s.data.moves.record(&agent).is_some(),
            "closed watch erased new move"
        );
        switch::apply_notice(&mut s.data, &current, &watch, None, 0);
        assert!(s.data.moves.record(&agent).is_none());
    });
}

#[test]
fn a_queued_harness_notice_from_the_previous_computer_is_ignored() {
    use crate::source::agent_dialogs::switch;

    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let shed = computer_with_home(&[&agent], "shed");
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    let mut w = on_workshop(&workshop);
    open(&mut w, "Workshop");
    let mut previous = None;
    w.rt.update(|s, _| {
        previous = s.live.as_ref().unwrap().reach(&mut s.data, &agent);
    });
    let previous = previous.expect("the workshop's connection");
    w.hold_elsewhere(&agent, &computers, (SHED_BOX, "Shed"));
    w.until("following the harness on the shed", |rt| {
        drawn(rt, "on Shed") && rt.state.data.moves.watching(&agent)
    });
    let sample = json_of(include_str!(
        "../../../fixtures/harness-switch-app-v1/status-check.json"
    ));
    let running = serde_json::from_value(sample["replies"][0]["switch"].clone()).unwrap();
    w.rt.update(|s, _| {
        let current = s.live.as_ref().unwrap().reach(&mut s.data, &agent).unwrap();
        let watch = s.data.moves.watch_id(&agent).unwrap().clone();
        switch::apply_notice(&mut s.data, &current, &watch, Some(running), 0);
        assert!(s.data.moves.record(&agent).is_some());
        // A resync saying no move is open was queued just before the handover.
        switch::apply_notice(&mut s.data, &previous, &watch, None, 0);
        assert!(
            s.data.moves.record(&agent).is_some(),
            "the previous computer cleared the move"
        );
        switch::apply_notice(&mut s.data, &current, &watch, None, 0);
        assert!(s.data.moves.record(&agent).is_none());
    });
}

#[test]
fn the_models_a_move_could_pick_are_read_again_from_the_computer_that_holds_it_now() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let shed = computer_with_home(&[&agent], "shed");
    workshop.reply(CHOICES, models(&["claude-haiku-4-5"]));
    shed.reply(
        CHOICES,
        models(&["claude-haiku-4-5", "claude-opus-5-5", "claude-sonnet-4-5"]),
    );
    // Each computer's Prefrontal lists Claude Code and Model Runner, whose
    // models are read next.
    let targets = json_of(include_str!(
        "../../../fixtures/harness-switch-targets-v1/targets-thalamus-opencode2.json"
    ));
    let targets = bytes(&json!({"result": targets["replies"][0]}));
    workshop.reply("agent.switch_targets", targets.clone());
    shed.reply("agent.switch_targets", targets);
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    let mut w = window_with(|s, agent| {
        // A move to another harness starts only from OpenCode or Claude Code.
        let opencode = alfonso_core::wire::harness_switch::OPENCODE;
        if let Some(held) = s.model.agents.iter_mut().find(|held| held.id == agent) {
            held.harness = opencode.into();
        }
        if let Some(session) = s
            .data
            .residences
            .rows
            .get_mut(agent)
            .and_then(|row| row.residence.as_mut())
        {
            session.harness = opencode.into();
        }
        place_elsewhere(s, agent, &computers, (WORKSHOP_BOX, "Workshop"));
    });
    w.until("the workshop's details", |rt| {
        rt.state.data.details.by_agent.contains_key(&agent)
    });
    assert_eq!(
        w.rt.state.agent(&agent).map(|held| held.harness.as_str()),
        Some(alfonso_core::wire::harness_switch::OPENCODE)
    );
    // The workshop is asked for its lists of models, and holds the first.
    let held = workshop.pause_reply(CHOICES);
    open(&mut w, "Workshop");
    w.until("the workshop asked for its lists of models", |_| {
        workshop.asked().iter().any(|asked| asked.method == CHOICES)
    });

    w.hold_elsewhere(&agent, &computers, (SHED_BOX, "Shed"));
    w.until("the note that it lives on the shed", |rt| {
        drawn(rt, "on Shed")
    });
    assert_eq!(
        w.rt.state.agent(&agent).map(|held| held.harness.as_str()),
        Some(alfonso_core::wire::harness_switch::OPENCODE)
    );
    w.until("the shed's lists of models", |_| shed.answered(CHOICES) > 0);
    let _ = held.send(());
    for _ in 0..5 {
        w.idle();
    }

    let rect = crate::screen_tests::rect_of(&w.rt, HARNESS_MOVE).expect("Move… is drawn");
    crate::screen_tests::click(&mut w.rt, rect);
    w.until("the shed's three models in the choice", |rt| {
        rt.elements()
            .iter()
            .filter(|node| {
                !node.exiting
                    && node
                        .key
                        .as_deref()
                        .is_some_and(|key| key.starts_with(MODEL_ROW))
            })
            .count()
            == 3
    });
}
