use alfonso_core::{
    panes::settings::review::{PlanAnswer, PlanId},
    wire::{
        setting_status::RecordKey,
        spend_limits::{Computer, Sent, Stamp},
    },
};
use serde_json::Value;
use subc_client_rs::ConfigEditAction;

use super::{
    super::super::delivery::{self, Unit},
    samples::MONTH,
    *,
};
use crate::{
    dialog::{
        Dialog,
        budget::{APPLY, BACK, Opened},
    },
    source::settings_reads::take_level_plan,
};

const OFFICE: &str = "dddddddddddddddddddddddddddddddd";
const PORTABLE: &str = "cccccccccccccccccccccccccccccccc";
const STUDIO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn record(n: u8) -> RecordKey {
    RecordKey::new(format!("{n:032x}"), format!("{n:064x}")).unwrap()
}

fn delivered(key: &RecordKey, targets: Vec<Value>) -> Value {
    json!({"id":key.id(), "digest":key.digest(), "known":true, "kind":"fleet-setting/v1",
        "targets_complete":true, "targets":targets})
}

fn target(id: &str, state: &str) -> Value {
    let mut row = json!({"machine_id":id,"state":state});
    if matches!(state, "applied" | "applied_overridden" | "refused") {
        row["result_at_ms"] = json!(REGISTERED);
        row["revision"] = json!(1);
    }
    row
}

fn set_record(row: &mut Value, key: &RecordKey) {
    row["record_id"] = json!(key.id());
    row["record_digest"] = json!(key.digest());
}

fn open_cold(w: &mut Window) {
    show_shared(&mut w.rt);
    button(&mut w.rt, "budget-where-it-applies-");
    until(&mut w.rt, "the checked cold delivery sections", |rt| {
        let results = delivery::results(&rt.state, None);
        !results.sections.is_empty()
            && results.sections.iter().all(|section| {
                section
                    .status
                    .is_some_and(|status| status.targets_complete && !status.targets.is_empty())
            })
    });
    w.no_confirmation();
}

#[test]
fn shared_budget_results_cold_open_keeps_two_periods_and_a_newer_refusal_distinct() {
    let mut samples = Samples::new();
    let (daily, refused, monthly) = (record(1), record(2), record(3));
    let mut month = samples.clone();
    month.operation(MONTH, br#"{"set":30}"#);
    let mut month_row = month.status["subjects"][0].clone();
    set_record(&mut month_row, &monthly);
    let day_row = &mut samples.status["subjects"][0];
    set_record(day_row, &daily);
    day_row["pending"] = json!({"record_id":refused.id(),"record_digest":refused.digest(),"generation":2,"state":"refused"});
    samples.status["subjects"]
        .as_array_mut()
        .unwrap()
        .insert(0, month_row);
    samples.deliveries = Some(json!({"records":[
        delivered(&refused, vec![target(MACHINE, "refused")]),
        delivered(&monthly, vec![target(MACHINE, "applied_overridden")]),
        delivered(&daily, vec![target(MACHINE, "applied")]),
    ]}));
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    open_cold(&mut w);
    let view = delivery::results(&w.rt.state, None);
    assert_eq!(
        view.sections
            .iter()
            .map(|s| (s.unit, s.key, s.accepted, s.newer, s.change))
            .collect::<Vec<_>>(),
        [
            (Unit::OverallDay, Some(&daily), true, false, None),
            (Unit::OverallDay, Some(&refused), false, true, None),
            (Unit::OverallMonth, Some(&monthly), true, false, None),
        ]
    );
    for words in [
        "Daily limit · All paid usage",
        "Monthly limit · All paid usage",
        "Newer change",
        "Applied",
        "Refused",
        "Monthly limit overridden",
    ] {
        until(&mut w.rt, words, |rt| dialog_words(rt, words));
    }
    assert!(!dialog_words(&w.rt, "$12.00"));
    assert!(!dialog_words(&w.rt, "$30.00"));
    assert!(!dialog_words(&w.rt, "Use shared limit here"));
    let read = w
        .service
        .calls()
        .into_iter()
        .find(|r| r.operation() == "callosum.fleet_record_status")
        .unwrap();
    assert_eq!(
        read.body["params"]["records"],
        json!([daily, refused, monthly])
    );
}

fn names(w: &mut Window, computers: &[(&str, &str)]) {
    w.rt.update(|s, _| {
        let mut read = s
            .data
            .spending
            .read
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .clone();
        read.status.fleet.computers = Sent::Read(
            computers
                .iter()
                .map(|(id, name)| Computer {
                    id: Some((*id).into()),
                    this: None,
                    name: Some((*name).into()),
                    time_zone: None,
                    written_at_ms: Stamp::Absent,
                    stale: None,
                    limits_match: None,
                    differs: None,
                })
                .collect(),
        );
        Shown::apply(&mut s.data.spending, |held| held.take_on(w.epoch, Ok(read)));
    });
}

fn result_names(
    w: &mut Window,
    targets: &[Value],
    computers: &[(&str, &str)],
    expected: &[(&str, &str)],
) {
    names(w, computers);
    assert!(!targets.is_empty());
    open_cold(w);
    let mut previous = f32::NEG_INFINITY;
    for (name, state) in expected {
        until(&mut w.rt, name, |rt| dialog_words(rt, name));
        let elements = dialog_elements(&w.rt);
        let named = elements
            .iter()
            .find(|e| e.text.as_deref() == Some(*name))
            .unwrap();
        let row = elements
            .iter()
            .find(|e| e.role == "listitem" && under(&named.path, &e.path))
            .unwrap();
        assert!(row.rect[1] > previous, "{name} appeared out of order");
        previous = row.rect[1];
        assert!(
            elements
                .iter()
                .any(|e| under(&e.path, &row.path) && e.text.as_deref() == Some(*state)),
            "wrong delivery state for {name}"
        );
    }
    assert_eq!(
        dialog_elements(&w.rt)
            .iter()
            .filter(|e| e.role == "listitem")
            .count(),
        targets.len()
    );
    for t in targets {
        assert!(!dialog_words(&w.rt, t["machine_id"].as_str().unwrap()));
    }
}

fn named_window(targets: &[Value]) -> Window {
    let mut samples = Samples::new();
    let key = record(1);
    set_record(&mut samples.status["subjects"][0], &key);
    samples.deliveries = Some(json!({"records":[delivered(&key, targets.to_vec())]}));
    Window::with_reply(CheckOutcome::Approved, samples)
}

#[test]
fn shared_budget_results_named_rows_match_their_delivery_and_r9_order() {
    let targets = vec![
        target(STUDIO, "applied"),
        target(PORTABLE, "pending"),
        json!({"machine_id":OFFICE,"state":"waiting","reason":"guard_unavailable"}),
        target(MACHINE, "applied_overridden"),
    ];
    result_names(
        &mut named_window(&targets),
        &targets,
        &[
            (STUDIO, "Studio"),
            (MACHINE, "Other name for this computer"),
            (PORTABLE, "Portable"),
            (OFFICE, "Office"),
        ],
        &[
            ("This computer", "Daily limit overridden"),
            ("Office", "Waiting for this computer"),
            ("Portable", "No confirmation yet"),
            ("Studio", "Applied"),
        ],
    );
}

#[test]
fn shared_budget_results_unmatched_target_gets_no_guessed_name_or_state() {
    let targets = vec![target(MACHINE, "applied"), target(OFFICE, "refused")];
    result_names(
        &mut named_window(&targets),
        &targets,
        &[(PORTABLE, "Portable"), (STUDIO, "Studio")],
        &[
            ("This computer", "Applied"),
            ("Name unavailable", "Refused"),
        ],
    );
}

fn publish_results(samples: Samples) -> Window {
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    let apply = w.open_review();
    Input::Assistive.press(&mut w.rt, &apply);
    w.await_publish("the one publication that produced these results");
    w.service.answer_publish();
    until(&mut w.rt, "the pinned publication results", |rt| {
        frame(&rt.state, Frame::Published)
    });
    let mut applied = w.samples.clone();
    applied.day(3, 20, Some(15));
    w.rt.update(|s, _| install_pair(s, w.epoch, &applied));
    w
}

fn restore_plan(s: &App) -> Option<&PlanId> {
    match &*s.windows.get(s.windows.first_id()).dialog {
        Some(Dialog::Budget(opened)) => match &**opened {
            Opened::Restore { plan, .. } => Some(plan),
            _ => None,
        },
        _ => None,
    }
}

fn ordinary_applies(s: &App) -> Vec<&alfonso_core::gate::Operation> {
    s.settings_reads
        .calls
        .as_ref()
        .unwrap()
        .iter()
        .filter_map(|request| match request {
            Request::LevelApply { operation, .. } => Some(operation),
            _ => None,
        })
        .collect()
}

fn open_restore(w: &mut Window, prefix: &str, label: &str) -> PlanId {
    let shortcut = control(&mut w.rt, prefix);
    assert_eq!(shortcut.label.as_deref(), Some(label));
    click(&mut w.rt, shortcut.rect);
    until(&mut w.rt, "the ordinary one-period restore plan", |rt| {
        restore_plan(&rt.state).is_some()
    });
    let plan = restore_plan(&w.rt.state).unwrap().clone();
    let requests = w.rt.state.settings_reads.calls.as_ref().unwrap();
    let edits = requests
        .iter()
        .filter_map(|r| match r {
            Request::LevelPlan { id, edits, .. } if id == &plan => Some(edits.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(
        matches!(edits.as_slice(), [[edit]] if edit.module_id == limits::MODULE
        && edit.path == DAY && matches!(edit.action, ConfigEditAction::Remove { .. }))
    );
    assert_eq!(
        serde_json::to_value(edits[0][0].clone()).unwrap(),
        json!({"module_id":limits::MODULE,"path":DAY,"layer":"user","remove":true})
    );
    assert!(ordinary_applies(&w.rt.state).is_empty());
    plan
}

fn answer_restore(rt: &mut Runtime<App>, id: &PlanId, inherited: u64) {
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let changes = &mut sample["reply"]["view"]["plan"]["changeset"];
    changes["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(limits::MODULE);
    changes["fields"] = json!([{
        "module_id":limits::MODULE, "path":DAY,
        "old":{"kind":"value","value":15}, "old_source":"user",
        "new":{"kind":"value","value":inherited}, "new_source":"fleet",
        "apply":"live", "reasons":[]
    }]);
    let plan = settings::decode_plan(sample["reply"].to_string().as_bytes()).unwrap();
    rt.update(|s, _| take_level_plan(&mut s.data, id, PlanAnswer::Plan(plan)));
    control(rt, APPLY);
}

#[test]
fn shared_budget_results_page_shortcut_uses_the_local_plan_without_any_shared_handoff() {
    let mut w = Window::new(CheckOutcome::Approved);
    let plan = open_restore(
        &mut w,
        "budget-restore-",
        "Use shared daily limit… All paid usage",
    );
    answer_restore(&mut w.rt, &plan, 12);
    button(&mut w.rt, APPLY);
    let applies = ordinary_applies(&w.rt.state);
    assert!(matches!(applies.as_slice(), [apply] if apply.kind == "config.apply"));
    w.no_confirmation();
}

#[test]
fn shared_budget_results_accepted_shortcut_applies_exactly_one_local_plan() {
    let mut samples = Samples::new();
    samples.status_after_publish = Some(samples.proof());
    let mut w = publish_results(samples);
    let plan = open_restore(&mut w, "budget-results-restore", "Use shared limit here");
    text(&mut w.rt, "Remove the override on this computer.");
    text(
        &mut w.rt,
        "This computer will follow the shared daily limit, including future changes. The monthly limit stays at $30.00.",
    );
    answer_restore(&mut w.rt, &plan, 20);
    button(&mut w.rt, APPLY);
    let applies = ordinary_applies(&w.rt.state);
    assert!(matches!(applies.as_slice(), [apply] if apply.kind == "config.apply"));
    assert_eq!(
        w.publishes().len(),
        1,
        "restore must not add a shared handoff"
    );
    w.check_prompt();
}

#[test]
fn shared_budget_results_restore_back_and_escape_leave_no_staged_removal() {
    for escape in [false, true] {
        let mut samples = Samples::new();
        samples.status_after_publish = Some(samples.proof());
        let mut w = publish_results(samples);
        let plan = open_restore(&mut w, "budget-results-restore", "Use shared limit here");
        answer_restore(&mut w.rt, &plan, 20);
        if escape {
            key(&mut w.rt, Key::Escape, Mods::default());
        } else {
            button(&mut w.rt, BACK);
        }
        until(&mut w.rt, "the restore review closing", |rt| {
            restore_plan(&rt.state).is_none()
        });
        assert!(!w.rt.state.data.settings.drafts.contains_key(&plan.key));
        assert!(ordinary_applies(&w.rt.state).is_empty());
        assert_eq!(w.publishes().len(), 1);
        w.check_prompt();
    }
}

#[test]
fn shared_budget_results_pending_only_or_conflicting_digest_cannot_offer_restore() {
    for pending in [false, true] {
        let mut samples = Samples::new();
        let mut status = samples.proof();
        if pending {
            status["subjects"][0]["state"] = json!("refused");
        } else {
            status["subjects"][0]["record_digest"] = json!("d".repeat(64));
        }
        samples.status_after_publish = Some(status);
        let w = &mut publish_results(samples);
        until(&mut w.rt, "the pending-only or mismatched results", |rt| {
            let pin = published(&rt.state, owner(&rt.state).unwrap()).unwrap();
            let shown = delivery::results(&rt.state, Some(&pin));
            match shown.sections.as_slice() {
                [pinned] if pending => pinned.key == Some(&pin.key) && !pinned.accepted,
                [pinned, conflict] if !pending => {
                    !pinned.accepted && conflict.accepted && conflict.key.is_none()
                }
                _ => false,
            }
        });
        assert!(
            element(&w.rt, |e| e.label.as_deref()
                == Some("Use shared limit here"))
            .is_none()
        );
        assert!(!w.rt.state.data.settings.drafts.contains_key(&limits::key()));
        assert!(ordinary_applies(&w.rt.state).is_empty());
        assert_eq!(w.publishes().len(), 1);
    }
}
