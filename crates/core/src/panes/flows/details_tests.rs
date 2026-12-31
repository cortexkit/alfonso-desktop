//! What a picked flow's details say: where it came from, what it may call,
//! where its output goes, its recent runs and whether it may be uninstalled.

use serde_json::{Value, json};

use crate::wire::flows;

use super::*;

const AT: NameClock = NameClock {
    now: 1_796_310_000_000,
    zone: Zone::Utc,
};

/// The catalog's names for two modules, as the daemon declares them.
fn catalog() -> ModuleNames {
    ModuleNames::from_catalog(
        &serde_json::from_value(json!({"op":"catalog.list","generation":1,"modules":[
            {"module_id":"prefrontal","display_name":"Agent coordination","roles":[],"control_ops":[]},
            {"module_id":"plexus","display_name":"Service Connections","roles":[],"control_ops":[]},
        ]}))
        .unwrap(),
    )
}

/// One flow in the overview and read in full, picked, with `row`'s fields
/// over a plain row and `full`'s over a plain details reply.
fn shown(row: Value, full: Value) -> Flows {
    let mut flow = json!({"flow_id":"f","title":"Board hygiene","purpose":"Keeps boards tidy.","state":"enabled","version":1,"owner":"Mae"});
    for (key, value) in row.as_object().unwrap() {
        flow[key] = value.clone();
    }
    let mut details = flow.clone();
    for (key, value) in full.as_object().unwrap() {
        details[key] = value.clone();
    }
    let mut held = Flows::default();
    held.apply_list(None, flows::overview(&json!({"flows":[flow]})));
    held.apply_details("f".into(), flows::details(&details));
    pick(&mut held, "f".into());
    held
}

fn view<'a>(held: &'a Flows, model: &Model) -> DetailView<'a> {
    details(
        held,
        Selection {
            query: "",
            alone: false,
            clock: AT,
        },
        model,
        &catalog(),
        AT.now,
        Instant::now(),
        Zone::Utc,
    )
    .unwrap()
}

fn fact<'a>(view: &'a DetailView<'_>, label: &str) -> Option<&'a str> {
    view.sections.iter().find_map(|section| match section {
        Section::Facts(facts) => facts
            .iter()
            .find(|fact| fact.label == label)
            .map(|fact| fact.value.as_str()),
        _ => None,
    })
}

fn text<'a>(view: &'a DetailView<'_>, id: &str) -> Option<&'a str> {
    view.sections.iter().find_map(|section| match section {
        Section::Text { id: at, text, .. } if *at == id => Some(text.as_str()),
        _ => None,
    })
}

/// The sample's first Alfonso, as the id `Mae` with a name of its own.
fn named_mc(model: &mut Model) {
    let agent = &mut model.agents[0];
    agent.id = "Mae".into();
    agent.name = "Magic Context".into();
}

const PAUSED_DESKTOP: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/flows-phone-v1.13/details-paused-desktop.json"
));
const PAUSED_PHONE: &str = include_str!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../fixtures/flows-phone-v1.13/details-paused-phone.json"
));

fn show_recorded_row(row: &Value) -> Flows {
    let id = row["flow_id"].as_str().unwrap();
    let mut held = Flows::default();
    held.apply_list(None, flows::overview(&json!({"flows": [row]})));
    held.apply_details(id.into(), flows::details(row));
    pick(&mut held, id.into());
    held
}

fn offered_toggle(detail: &DetailView<'_>) -> Option<flows::Toggle> {
    detail.sections.iter().find_map(|section| match section {
        Section::Toggle(control) => Some(control.action),
        _ => None,
    })
}

#[test]
fn flows_held_by_restore_show_the_service_reason_instead_of_paused_by_and_offer_no_resume() {
    let mut overview: Value =
        serde_json::from_str(fixture!("restore-rows-v1-pretag/overview.json")).unwrap();
    let full: Value =
        serde_json::from_str(fixture!("restore-rows-v1-pretag/details.json")).unwrap();
    let id = full["flow_id"].as_str().unwrap();
    let mut held = Flows::default();
    // A held row can't offer Resume even if an inconsistent action list names it.
    overview["flows"][0]["allowed_actions"] = json!(["resume"]);
    let wrapped = json!({"result": overview});
    held.apply_list(None, flows::overview_reply(wrapped.to_string().as_bytes()));
    held.apply_details(id.into(), flows::details(&full));
    pick(&mut held, id.into());
    let model = Model::sample(0);
    let details = view(&held, &model);
    assert_eq!(
        fact(&details, "State"),
        Some("Off since this computer was brought back")
    );
    assert_eq!(fact(&details, "Why"), full["disabled"]["reason"].as_str());
    assert_eq!(fact(&details, "Paused by"), None);
    assert_eq!(offered_toggle(&details), None);
    assert_eq!(details.flow.disabled_code.as_deref(), Some("restored"));
}

#[test]
fn flows_history_uses_the_producer_reason_for_an_unknown_cause_and_needs_a_reason() {
    let reply: Value =
        serde_json::from_str(fixture!("flows-causes-v1-pretag4/phone-undo-reminder.json")).unwrap();
    let mut row = reply["overview"]["flows"][0].clone();
    let sentence = "Its schedule was withdrawn.";
    row["causes"][0]["code"] = json!("schedule_withdrawn");
    row["over_reason"] = json!(sentence);
    let reason = |row: &Value| {
        let (overview, unreadable) = flows::overview(&json!({"flows":[row]})).unwrap();
        assert!(unreadable.is_empty());
        over_words(&overview.flows[0]).map(str::to_owned)
    };
    assert_eq!(reason(&row).as_deref(), Some(sentence));

    row["causes"] = reply["overview"]["flows"][0]["causes"].clone();
    row.as_object_mut().unwrap().remove("over_reason");
    assert_eq!(reason(&row), None);
}

#[test]
fn a_late_reminder_may_run_on_resume_but_the_schedule_alone_cannot_promise_it() {
    let sample: Value =
        serde_json::from_str(fixture!("flows-phone-v1.13/overview-own-remind-at.json")).unwrap();
    let mut row = sample["flows"][0].clone();
    row["state"] = json!("disabled");
    row["allowed_actions"] = json!(["resume", "uninstall"]);
    row["runs"] = json!([]);
    let due = 1_777_595_400_000;
    let hint = |row: &Value, now| {
        let held = show_recorded_row(row);
        let mut model = Model::sample(0);
        model.now = now;
        view(&held, &model)
            .sections
            .iter()
            .find_map(|section| match section {
                Section::Toggle(control) if control.action == Toggle::Resume => Some(control.hint),
                _ => None,
            })
            .expect("Resume")
    };
    let late = "This reminder is due. It may run as soon as you resume it.";
    let passed = "The scheduled time has passed.";
    for template in ["remind-at", "cortexkit--flow-remind-at"] {
        row["template"] = json!(template);
        assert_eq!(hint(&row, due + 15000), late);
        assert_eq!(
            hint(&row, due - 1),
            "This automation has one scheduled time."
        );
        assert_eq!(hint(&row, 1_777_597_200_000), passed);
    }
    row["template"] = json!("other");
    assert_eq!(hint(&row, due + 15000), passed);
    row["template"] = json!("remind-at");
    row["runs"] = json!([{"outcome":"pending", "run_id":"run-example", "trigger":"schedule", "admitted_at_ms":due+15000}]);
    assert_eq!(hint(&row, due + 15000), passed);
    row["state"] = json!("enabled");
    row["allowed_actions"] = json!(["pause", "uninstall"]);
    let held = show_recorded_row(&row);
    let mut model = Model::sample(0);
    model.now = due + 600000;
    let visible = view(&held, &model);
    assert_eq!(fact(&visible, "State"), Some("Scheduled time passed"));
    assert!(visible.sections.iter().any(|section| matches!(section, Section::Runs{rows,..} if rows.len()==1 && rows[0].text.starts_with("Pending"))));
    let repeated: Value = serde_json::from_str(PAUSED_DESKTOP).unwrap();
    assert!(hint(&repeated, due).contains("Runs it missed"));
}

#[test]
fn flows_recorded_paused_rows_offer_resume_and_the_test_archive_offers_no_actions() {
    let model = Model::sample(0);
    for reply in [PAUSED_PHONE, PAUSED_DESKTOP] {
        let row: Value = serde_json::from_str(reply).unwrap();
        let held = show_recorded_row(&row);
        let detail = view(&held, &model);
        assert_eq!(fact(&detail, "Paused by"), Some("You"));
        assert_eq!(offered_toggle(&detail), Some(flows::Toggle::Resume));
        assert!(uninstallable(detail.flow));
    }
    // The test represents an archived Fonso by changing only the actions
    // Automations would return for its flow.
    let mut archived: Value = serde_json::from_str(PAUSED_DESKTOP).unwrap();
    archived["allowed_actions"] = json!([]);
    let held = show_recorded_row(&archived);
    let detail = view(&held, &model);
    assert_eq!(offered_toggle(&detail), None);
    assert!(!uninstallable(detail.flow));
}

#[test]
fn flows_recorded_persona_copy_can_only_pause_and_a_switched_off_copy_has_no_actions() {
    let model = Model::sample(0);
    let on: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/flows-phone-v1.13/overview-managed-by-persona.json"
    )))
    .unwrap();
    let off: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../fixtures/flows-phone-v1.13/details-persona-switch-disabled.json"
    )))
    .unwrap();
    for (row, offered) in [(&on["flows"][0], Some(flows::Toggle::Pause)), (&off, None)] {
        let held = show_recorded_row(row);
        let detail = view(&held, &model);
        assert_eq!(offered_toggle(&detail), offered);
        assert!(!uninstallable(detail.flow));
    }
}

#[test]
fn flows_wait_for_move_approval_without_saying_the_owner_paused_them() {
    let model = Model::sample(0);
    // The test makes the paused reply represent a move waiting for approval.
    let mut moved: Value = serde_json::from_str(PAUSED_DESKTOP).unwrap();
    moved["disabled"]["by"] = json!("owner");
    moved["disabled"]["reason"] = json!("moved_pending_approval");
    let actions = moved["allowed_actions"].clone();
    for (actions, offered) in [(json!([]), None), (actions, Some(flows::Toggle::Resume))] {
        moved["allowed_actions"] = actions;
        let held = show_recorded_row(&moved);
        let detail = view(&held, &model);
        assert_eq!(
            fact(&detail, "Why"),
            Some("Waits for your approval on this computer")
        );
        assert_eq!(fact(&detail, "Paused by"), None);
        assert_eq!(offered_toggle(&detail), offered);
    }
}

#[test]
fn recorded_moved_flows_keep_the_reason_and_only_wait_when_approval_is_pending() {
    let overview: Value =
        serde_json::from_str(fixture!("flows-phone-v1.14-moved/overview-moved.json")).unwrap();
    let model = Model::sample(0);
    assert_eq!(overview["flows"][0]["disabled"]["code"], "waits_for_card");
    assert_eq!(overview["flows"][1]["disabled"]["code"], "declined");
    assert_eq!(overview["flows"][2]["disabled"]["code"], "waits_for_key");
    for (index, state, why) in [
        (
            0,
            "Waiting for approval",
            "Waits for your approval on this computer",
        ),
        (
            1,
            "Not running",
            "It came along when its Fonso moved here and doesn't run yet, because you declined its approval. If you want it after all, ask its Fonso to install a new version of it.",
        ),
        (
            2,
            "Waiting for key access",
            "Waits for your approval on this computer",
        ),
    ] {
        let held = show_recorded_row(&overview["flows"][index]);
        let detail = view(&held, &model);
        assert_eq!(fact(&detail, "State"), Some(state));
        assert_eq!(fact(&detail, "Why"), Some(why));
        assert_eq!(fact(&detail, "Paused by"), None);
    }
}

/// The producer's recording of such a row comes later; its three members are
/// put here into a recorded row of an automation that somebody paused.
#[test]
fn an_automation_that_a_restore_switched_off_was_paused_by_nobody() {
    let recorded: Value =
        serde_json::from_str(fixture!("restore-resume-v1-pretag/no-request.json")).unwrap();
    let mut row = recorded["details"].clone();
    let model = Model::sample(0);
    let sentence =
        "This automation was brought back from a backup and stays off until it's resumed.";
    for (reason, why) in [
        (json!(sentence), sentence),
        (Value::Null, "It was brought back from a backup"),
    ] {
        row["disabled"] = json!({"by": "restore", "code": "restored", "reason": reason});
        let held = show_recorded_row(&row);
        let detail = view(&held, &model);
        assert_eq!(fact(&detail, "Why"), Some(why));
        assert_eq!(fact(&detail, "Paused by"), None);
    }
    row["disabled"] = json!({"by": "operator", "reason": "pause by operator"});
    let held = show_recorded_row(&row);
    assert_eq!(fact(&view(&held, &model), "Paused by"), Some("You"));
}

#[test]
fn replacement_pauses_are_not_personal_pauses() {
    let snapshot: Value = serde_json::from_str(fixture!(
        "flows-replacement-v1-pretag/phone-replacement.json"
    ))
    .unwrap();
    let rows = snapshot["flows"].as_array().unwrap();
    let model = Model::sample(0);
    assert_eq!(rows.len(), 5);
    for row in rows {
        let held = show_recorded_row(row);
        let detail = view(&held, &model);
        match row["flow_id"].as_str().unwrap() {
            "normal" | "ownerless" => {
                assert_eq!(fact(&detail, "Paused by"), None);
                assert_eq!(offered_toggle(&detail), Some(flows::Toggle::Resume));
                assert!(uninstallable(detail.flow));
                assert_eq!(
                    fact(&detail, "Why"),
                    Some("This automation paused because this computer was replaced.")
                );
                let mut other = row.clone();
                other["disabled"]["causes"][0]["code"] = json!("other");
                assert_eq!(
                    fact(&view(&show_recorded_row(&other), &model), "Paused by"),
                    Some("You")
                );
            }
            "person-paused" | "fresh-arrival" => {
                assert_eq!(fact(&detail, "Paused by"), Some("You"))
            }
            "pending-move" => {
                assert_eq!(fact(&detail, "Paused by"), None);
                assert_eq!(fact(&detail, "Why"), row["disabled"]["reason"].as_str());
            }
            _ => panic!("unexpected row"),
        }
    }
}

#[test]
fn moved_flow_codes_choose_waiting_or_not_running() {
    let overview: Value =
        serde_json::from_str(fixture!("flows-phone-v1.14-moved/overview-moved.json")).unwrap();
    let model = Model::sample(0);
    for (code, reason, state) in [
        (
            "waits_for_card",
            "moved_pending_approval",
            "Waiting for approval",
        ),
        (
            "waits_for_key",
            "moved_pending_approval",
            "Waiting for key access",
        ),
        ("declined", "The card was declined.", "Not running"),
        (
            "not_checked",
            "The move has not been checked.",
            "Not running",
        ),
        ("a_future_code", "The flow cannot run here.", "Not running"),
    ] {
        let mut row = overview["flows"][0].clone();
        row["disabled"]["code"] = json!(code);
        row["disabled"]["reason"] = json!(reason);
        let held = show_recorded_row(&row);
        let detail = view(&held, &model);
        assert_eq!(detail.flow.disabled_code.as_deref(), Some(code));
        assert_eq!(fact(&detail, "State"), Some(state), "{code}");
        assert_eq!(
            super::list::display_state(detail.flow, &model),
            state,
            "{code}"
        );
        assert_eq!(fact(&detail, "Paused by"), None);
    }
}

#[test]
fn moved_flow_without_a_code_uses_the_older_reason() {
    let overview: Value =
        serde_json::from_str(fixture!("flows-phone-v1.14-moved/overview-moved.json")).unwrap();
    let model = Model::sample(0);
    for (index, state) in [(0, "Waiting for approval"), (1, "Not running")] {
        let mut row = overview["flows"][index].clone();
        row["disabled"].as_object_mut().unwrap().remove("code");
        let held = show_recorded_row(&row);
        let detail = view(&held, &model);
        assert_eq!(detail.flow.disabled_code, None);
        assert_eq!(fact(&detail, "State"), Some(state));
    }
}

/// Basal's next version says that a move paused the flow, with a sentence of
/// its own for what helps.
#[test]
fn a_flow_that_a_move_paused_names_nobody_and_says_what_helps() {
    let model = Model::sample(0);
    let mut moved: Value = serde_json::from_str(PAUSED_DESKTOP).unwrap();
    moved["disabled"] =
        json!({"by": "move", "reason": "Its key stayed on the old computer. Add it again."});
    let held = show_recorded_row(&moved);
    let detail = view(&held, &model);
    assert_eq!(
        fact(&detail, "Why"),
        Some("Its key stayed on the old computer. Add it again.")
    );
    assert_eq!(fact(&detail, "Paused by"), None);
}

#[test]
fn an_archived_fonsos_flow_rests_and_counts_as_paused() {
    let mut model = Model::sample(0);
    let mut row: Value = serde_json::from_str(PAUSED_DESKTOP).unwrap();
    row["state"] = json!("enabled");
    row.as_object_mut().unwrap().remove("disabled");
    let owner = model.agents[0].id.clone();
    row["owner"] = json!(owner);
    let held = show_recorded_row(&row);
    assert_ne!(
        fact(&view(&held, &model), "State"),
        Some("Rests while Clio is archived")
    );
    model.agents[0].name = "Clio".into();
    model.agents[0].place = Some(
        serde_json::from_value(json!({
            "agent_id": owner, "status": "archived", "stale": false
        }))
        .unwrap(),
    );
    assert_eq!(
        fact(&view(&held, &model), "State"),
        Some("Rests while Clio is archived")
    );
}

#[test]
fn flows_output_to_the_audience_placeholder_names_who_the_flow_is_for() {
    let mut model = Model::sample(0);
    named_mc(&mut model);
    let sinks = json!({"manifest":{"sinks":[{"agent":"$audience"}]}});
    let everyone = shown(json!({"audience":{"kind":"global"}}), sinks.clone());
    assert_eq!(
        text(&view(&everyone, &model), "flow-sinks"),
        Some("Every Fonso")
    );
    let one = shown(json!({"audience":{"kind":"agent","id":"Mae"}}), sinks);
    assert_eq!(
        text(&view(&one, &model), "flow-sinks"),
        Some("Magic Context")
    );
    // `$self` is the Alfonso a copy was made for, and an id is named; the
    // same Alfonso twice is named once.
    let mixed = shown(
        json!({"audience":{"kind":"agent","id":"$self"}}),
        json!({"manifest":{"sinks":[{"agent":"$self"},{"agent":"Mae"},{"agent":"$audience"}]}}),
    );
    assert_eq!(
        text(&view(&mixed, &model), "flow-sinks"),
        Some("Magic Context")
    );
}

#[test]
fn flows_a_persona_flow_came_from_the_persona_named_as_a_persona() {
    let model = Model::sample(0);
    let persona = json!({"persona":{"id":"alfonso","package":"board-tidy","title":"Alfonso","source_kind":"module","off":false}});
    let held = shown(persona, json!({}));
    assert_eq!(
        fact(&view(&held, &model), "Came from"),
        Some("The Alfonso persona")
    );
    let untitled = shown(
        json!({"persona":{"id":"alfonso","package":"board-tidy","source_kind":"module","off":false}}),
        json!({}),
    );
    assert_eq!(
        fact(&view(&untitled, &model), "Came from"),
        Some("Fonso persona")
    );
}

#[test]
fn flows_it_may_call_names_each_module_with_its_operations_folded() {
    let model = Model::sample(0);
    let mut held = shown(
        json!({}),
        json!({"manifest":{"ops":[
            {"module":"prefrontal","op":"board.read"},
            {"module":"plexus","op":"github.read"},
            {"module":"prefrontal","op":"board.waits_on_me"},
            {"module":"prefrontal","op":"work.unsettled"},
            {"module":"magic-context","op":"notes.read"},
        ]}}),
    );
    let calls = |held: &Flows| {
        view(held, &model)
            .sections
            .into_iter()
            .find_map(|section| match section {
                Section::Calls { title, modules } => {
                    assert_eq!(title, "It may call");
                    Some(modules)
                }
                _ => None,
            })
            .expect("an It may call section")
    };
    let modules = calls(&held);
    assert_eq!(
        modules
            .iter()
            .map(|module| (module.summary.as_str(), module.open))
            .collect::<Vec<_>>(),
        [
            ("Agent coordination: 3 operations", false),
            ("Service Connections: 1 operation", false),
            // A module the catalog doesn't name goes by the app's own name for it.
            ("Context and Memory Manager: 1 operation", false),
        ]
    );
    assert_eq!(
        modules[0].operations,
        "board.read, board.waits_on_me, work.unsettled"
    );
    toggle_calls(&mut held, "f", "prefrontal");
    let modules = calls(&held);
    assert!(modules[0].open && !modules[1].open);
    toggle_calls(&mut held, "f", "prefrontal");
    assert!(!calls(&held)[0].open);
    // Picking another flow closes what was opened under this one.
    toggle_calls(&mut held, "f", "prefrontal");
    pick(&mut held, "other".into());
    assert!(held.opened_calls.is_empty());
}

#[test]
fn flows_recent_runs_show_the_five_newest_in_words() {
    let model = Model::sample(0);
    let start = 1_796_302_800_000_i64;
    let triggers = ["schedule", "event", "manual", "catch_up"];
    let runs = (0..8)
        .map(|i| {
            json!({"run_id":format!("r{i}"),"outcome":if i == 1 {"failed"} else {"succeeded"},
                "trigger":triggers[i % 4],
                "admitted_at_ms":start - i as i64 * 300_000})
        })
        .collect::<Vec<_>>();
    let held = shown(json!({}), json!({ "runs": runs }));
    let shown = view(&held, &model);
    let rows = shown
        .sections
        .iter()
        .find_map(|section| match section {
            Section::Runs { rows, .. } => Some(rows),
            _ => None,
        })
        .unwrap();
    assert_eq!(
        rows.iter().map(|row| row.text.as_str()).collect::<Vec<_>>(),
        [
            "Succeeded · on schedule · 3 Dec 13:00",
            "Failed · on an event · 3 Dec 12:55",
            "Succeeded · by hand · 3 Dec 12:50",
            "Succeeded · catch up · 3 Dec 12:45",
            "Succeeded · on schedule · 3 Dec 12:40",
        ]
    );
    assert_eq!(rows[1].tone, Tone::Failed);
}

#[test]
fn flows_a_flow_for_every_alfonso_installed_on_its_own_offers_uninstall_for_everyone() {
    let model = Model::sample(0);
    let uninstall = |held: &Flows| {
        view(held, &model)
            .sections
            .into_iter()
            .find_map(|section| match section {
                Section::Uninstall(control) => Some(control.hint),
                _ => None,
            })
    };
    let everyone = shown(json!({"audience":{"kind":"global"}}), json!({}));
    assert_eq!(
        uninstall(&everyone).as_deref(),
        Some("It stops for every Fonso on this computer. Its history stays.")
    );
    let one = shown(json!({"audience":{"kind":"agent","id":"Mae"}}), json!({}));
    assert_eq!(
        uninstall(&one).as_deref(),
        Some("It stops running on this computer. Its history stays.")
    );
    let copy = shown(
        json!({"audience":{"kind":"global"},"template":"remind-at"}),
        json!({}),
    );
    assert_eq!(uninstall(&copy), None);
}

/// A pane other than the one that took the first press shows the button at
/// rest, so a second window never offers the confirming press; one on its
/// way keeps its words.
#[test]
fn an_uninstall_readied_elsewhere_shows_at_rest() {
    let readied = Uninstall {
        label: "Press again to uninstall",
        armed: true,
        hint: "It stops running on this computer. Its history stays.".into(),
        enabled: true,
    }
    .at_rest();
    assert!(!readied.armed);
    assert_eq!(readied.label, "Uninstall");
    let leaving = Uninstall {
        label: "Uninstalling…",
        armed: false,
        hint: "".into(),
        enabled: true,
    }
    .at_rest();
    assert_eq!(leaving.label, "Uninstalling…");
}

#[test]
fn flows_only_a_copy_nothing_keeps_offers_uninstall_and_a_module_that_keeps_one_is_named() {
    let model = Model::sample(0);
    let controls = |held: &Flows| {
        view(held, &model)
            .sections
            .into_iter()
            .filter_map(|section| match section {
                Section::Uninstall(control) => Some(control.label.to_owned()),
                Section::Kept(words) => Some(words),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let row = |managed_by: Value| {
        let mut row = json!({"audience":{"kind":"agent","id":"Mae"},
            "persona":{"id":"alfonso","package":"board-tidy","title":"Alfonso","source_kind":"module","off":false}});
        if !managed_by.is_null() {
            row["managed_by"] = managed_by;
        }
        shown(row, json!({}))
    };
    // The persona only approves this copy's version; nothing keeps it.
    assert_eq!(controls(&row(Value::Null)), ["Uninstall"]);
    assert!(
        controls(&row(
            json!({"kind":"persona","persona_id":"alfonso","title":"Alfonso"})
        ))
        .is_empty()
    );
    // The module is named as the daemon's catalog names it.
    assert_eq!(
        controls(&row(json!({"kind":"module","module":"prefrontal"}))),
        ["Agent coordination keeps this automation in place, so it can’t be uninstalled here."]
    );
    // A keeper this app can't name still keeps the copy, and goes unnamed.
    for unnamed in [
        json!({"kind":"service","service":"later"}),
        json!({"kind":"module"}),
    ] {
        assert!(controls(&row(unnamed.clone())).is_empty(), "{unnamed}");
    }
}

/// An automation brought back from a backup can wait again for the approval it
/// had. It then waits, and nothing calls that an update.
#[test]
fn a_restored_automation_says_what_became_of_resume() {
    for (name, state, resume, offered) in [
        ("no-request", "Paused", None, true),
        ("delivery-unconfirmed", "Paused", None, true),
        (
            "card-confirmed",
            "Waiting for approval",
            Some("Waits for your approval"),
            false,
        ),
        (
            "waiting-for-key",
            "Waiting for key access",
            Some("Waits for access to a saved key"),
            false,
        ),
        (
            "declined",
            "Paused",
            Some("Not approved. Resume asks again."),
            true,
        ),
        (
            "expired",
            "Paused",
            Some("Not answered in time. Resume asks again."),
            true,
        ),
        (
            "key-not-granted",
            "Paused",
            Some("No access to its saved key. Resume asks again."),
            true,
        ),
        ("cancelled", "Paused", None, true),
    ] {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/restore-resume-v1-pretag"
        );
        let bytes = std::fs::read(std::path::Path::new(path).join(format!("{name}.json"))).unwrap();
        let recorded: Value = serde_json::from_slice(&bytes).unwrap();
        let held = show_recorded_row(&recorded["details"]);
        let detail = view(&held, &Model::sample(0));
        assert_eq!(fact(&detail, "State"), Some(state), "{name}");
        assert_eq!(fact(&detail, "Resume"), resume, "{name}");
        assert_eq!(fact(&detail, "Update"), None, "{name}");
        assert_eq!(
            offered_toggle(&detail),
            offered.then_some(flows::Toggle::Resume),
            "{name}"
        );
    }
}
