//! The time zone whose midnight starts the day of the limits: brought by the
//! first limit for all computers, picked on the page, and taken back to the
//! shared one. Each goes by a person's presses, up to the requests that the
//! app sends to the service.

use alfonso_core::panes::{
    approval_key::shared_settings::EACH,
    settings::{
        review::{PlanAnswer, PlanId},
        shared::CompanionState,
    },
    spending::day_start,
};
use alfonso_core::wire::spend_limits::{Computer, Difference, Sent, Stamp};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use subc_client_rs::{ConfigEdit, ConfigEditAction};

use super::{service::Reply, *};
use crate::source::settings_reads::{shared::day_start_left, take_level_plan};

mod pictures;

const MADRID: &str = "Europe/Madrid";
const LINE: &str = "The day starts at midnight in Europe/Madrid, on all your computers.";

/// This computer's Spending Tracker says, on this connection, that it counts
/// in `zone`.
fn counts_in(w: &mut Window, zone: &str) {
    let epoch = w.epoch;
    w.rt.update(|s, _| {
        let mut read = s.data.spending.read.clone().unwrap().unwrap();
        read.status.time_zone = Some(zone.to_owned());
        Shown::apply(&mut s.data.spending, |held| held.take_on(epoch, Ok(read)));
    });
}

const STUDIO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OFFICE: &str = "dddddddddddddddddddddddddddddddd";
const STUDIO_APART: &str =
    "A day on Studio starts at another hour. It uses the time zone Europe/London.";
const STUDIO_OWN: &str = "Studio has its own time zone, Europe/London, so its day starts at \
     another hour. Change it there, in Budgets \u{2192} This computer.";
const OFFICE_APART: &str =
    "A day on Office starts at another hour. It uses the time zone Asia/Tokyo.";

/// The report also names Studio, in London's zone, and Office, in Tokyo's.
fn others_differ(w: &mut Window) {
    let epoch = w.epoch;
    w.rt.update(|s, _| {
        let mut read = s.data.spending.read.clone().unwrap().unwrap();
        let computer = |id: &str, name: Option<&str>, zone: Option<&str>| Computer {
            id: Some(id.into()),
            this: Some(name.is_none()),
            name: name.map(str::to_owned),
            time_zone: zone.map(str::to_owned),
            written_at_ms: Stamp::Absent,
            stale: Some(false),
            limits_match: Some(name.is_none()),
            differs: zone.map(|zone| vec![Difference::TimeZone(zone.to_owned())]),
        };
        read.status.fleet.computers = Sent::Read(vec![
            computer(MACHINE, None, None),
            computer(STUDIO, Some("Studio"), Some("Europe/London")),
            computer(OFFICE, Some("Office"), Some("Asia/Tokyo")),
        ]);
        Shown::apply(&mut s.data.spending, |held| held.take_on(epoch, Ok(read)));
    });
}

/// The pane that shows Budgets.
fn pane(rt: &Runtime<App>) -> u64 {
    let window = rt.state.windows.first_id();
    crate::panes::analytics::budget_edit::pane_of(&rt.state, window).unwrap()
}

/// The one plan asked for of this computer's own settings, with its edit.
fn zone_plan(rt: &Runtime<App>) -> (PlanId, ConfigEdit) {
    let calls = rt.state.settings_reads.calls.as_ref().unwrap();
    let plans = calls.iter().filter_map(|call| match call {
        Request::LevelPlan { id, edits, .. } => Some((id.clone(), edits.clone())),
        _ => None,
    });
    let [(plan, edits)] = plans.collect::<Vec<_>>().try_into().expect("one plan");
    let [edit] = edits.try_into().expect("one edit");
    (plan, edit)
}

/// The service's plan of taking this computer's own zone away, after which
/// the change can be applied.
fn answer_zone_plan(rt: &mut Runtime<App>, plan: &PlanId) {
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let changes = &mut sample["reply"]["view"]["plan"]["changeset"];
    changes["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(limits::MODULE);
    changes["fields"] = json!([{
        "module_id":limits::MODULE, "path":limits::TIME_ZONE,
        "old":{"kind":"value", "value":"Europe/London"}, "old_source":"user",
        "new":{"kind":"value", "value":MADRID}, "new_source":"fleet",
        "apply":"live", "reasons":[]
    }]);
    let answer = settings::decode_plan(sample["reply"].to_string().as_bytes()).unwrap();
    rt.update(|s, _| take_level_plan(&mut s.data, plan, PlanAnswer::Plan(answer)));
    control(rt, crate::dialog::budget::APPLY);
}

/// The buttons that lead to one midnight, from the top.
fn ways_out(rt: &Runtime<App>) -> Vec<String> {
    let mut found: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.label.as_deref() == Some(day_start::USE_ONE))
        .collect();
    found.sort_by(|a, b| a.rect[1].total_cmp(&b.rect[1]));
    found.into_iter().filter_map(|e| e.key).collect()
}

/// The review of a daily limit of $20 for all computers, ready for Apply.
/// They share no zone yet, and this computer counts in Madrid's.
fn first_limit(prepare: impl FnOnce(&mut App)) -> (Window, String) {
    let mut samples = Samples::new();
    samples.absent_day();
    samples.plans_zone(MADRID);
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    counts_in(&mut w, MADRID);
    w.rt.update(|s, _| prepare(s));
    pick_shared(&mut w.rt);
    stage(&mut w.rt);
    text(&mut w.rt, "2 unsaved changes · All computers");
    text(
        &mut w.rt,
        "All paid usage · Daily limit: Not set → $20.00 · Start of the day: Europe/Madrid",
    );
    review(&mut w.rt);
    let apply = ready(&mut w.rt, &w.service);
    assert!(dialog_words(&w.rt, "Review 2 changes"));
    (w, apply)
}

fn payload(request: &service::Request) -> Value {
    let payload = request.body["params"]["payload_b64url"].as_str().unwrap();
    serde_json::from_slice(&URL_SAFE_NO_PAD.decode(payload).unwrap()).unwrap()
}

/// Waits for the `count`th shared setting to leave.
fn sent(w: &mut Window, count: usize) -> usize {
    let service = &w.service;
    until(&mut w.rt, "a shared setting leaving", |_| {
        publications(service).count() == count
    });
    let calls = w.service.calls();
    calls
        .iter()
        .rposition(|call| call.operation() == "fleet.setting_publish")
        .unwrap()
}

#[test]
fn the_first_shared_limit_is_sent_with_the_zone_this_computer_counts_in() {
    let (mut w, apply) = first_limit(|_| {});
    assert!(dialog_words(&w.rt, "$20.00"));
    assert!(dialog_words(&w.rt, LINE), "the review names the zone");
    w.no_confirmation();

    Input::Keyboard.press(&mut w.rt, &apply);
    let limit = sent(&mut w, 1);
    w.service.reply(limit, Reply::Sample);
    let zone = sent(&mut w, 2);
    w.service.reply(zone, Reply::Sample);
    let sent: Vec<_> = w.publishes().iter().map(payload).collect();
    assert_eq!(sent, [json!({"set":20}), json!({"set":"Europe/Madrid"})]);
    // One question for both, which names both.
    assert_eq!(
        *w.prompts.lock().unwrap(),
        [AppConfirmAction::ApproveGrant {
            targets: AppConfirmTargets::EveryComputer,
            summary: format!("{SUMMARY}, with the day starting at midnight in Europe/Madrid"),
        }]
    );
    let own = owner(&w.rt.state).unwrap();
    until(&mut w.rt, "both settings saved", |rt| {
        published(&rt.state, own).is_some() && !day_start_left(&rt.state, own)
    });
    w.rt.frame(0.);
    assert_eq!(w.publishes().len(), 2, "nothing goes out twice");
}

#[test]
fn a_zone_that_was_not_saved_is_said_and_one_from_another_computer_stands() {
    for (answer, left) in [
        (json!({"result":{"outcome":"hub_unavailable"}}), true),
        (json!({"result":{}}), true),
        (json!({"result":{"outcome":"stale"}}), false),
    ] {
        let (mut w, apply) = first_limit(|_| {});
        Input::Assistive.press(&mut w.rt, &apply);
        let limit = sent(&mut w, 1);
        w.service.reply(limit, Reply::Sample);
        let zone = sent(&mut w, 2);
        w.service.reply(zone, Reply::Body(answer));
        let own = owner(&w.rt.state).unwrap();
        until(&mut w.rt, "the zone's answer", |rt| {
            let reviews = &rt.state.data.approval_keys.shared_reviews;
            matches!(&reviews.active[&own.opening].opening, Some(Opening::Reviewed(review))
                if review.companion().is_some_and(|state| state != CompanionState::Out))
        });
        w.rt.frame(0.);
        assert_eq!(dialog_words(&w.rt, day_start::LIMIT_ALONE), left);
        assert_eq!(w.publishes().len(), 2);
    }
}

#[test]
fn a_limit_that_was_refused_leaves_the_zone_alone() {
    let (mut w, apply) = first_limit(|_| {});
    Input::Assistive.press(&mut w.rt, &apply);
    let limit = sent(&mut w, 1);
    let refused = json!({"result":{"outcome":"hub_unavailable"}});
    w.service.reply(limit, Reply::Body(refused));
    until(&mut w.rt, "the refusal", |rt| {
        frame(&rt.state, Frame::Offline("The hub isn’t available.", true))
    });
    assert_eq!(w.publishes().len(), 1);
}

#[test]
fn only_windows_says_that_it_asks_for_each() {
    for (system, says) in [(System::Windows, true), (System::Mac, false)] {
        let (w, _) = first_limit(|s| s.data.approval_keys.system = system);
        assert_eq!(dialog_words(&w.rt, EACH), says, "{system:?}");
    }
}

/// The page with `samples`, turned to the limits for all computers, while
/// this computer counts in `zone`.
fn page(samples: Samples, zone: &str) -> Window {
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    counts_in(&mut w, zone);
    pick_shared(&mut w.rt);
    w
}

/// Gives the keyboard to the control whose key starts with `prefix` and
/// presses Return on it.
fn press_return(rt: &mut Runtime<App>, prefix: &str) {
    let button = control(rt, prefix).key.unwrap();
    assert!(rt.accessibility_action(&button, accesskit::Action::Focus, None));
    key(rt, Key::Enter, Mods::default());
}

#[test]
fn another_zone_is_picked_from_the_keyboard_and_confirmed_like_a_limit() {
    let mut samples = Samples::new();
    samples.plans_zone(MADRID);
    samples.shares_zone("Europe/London");
    let mut w = page(samples, "Europe/London");
    text(&mut w.rt, "The day starts at midnight in Europe/London.");
    let change = control(&mut w.rt, "budget-day-start-");
    assert_eq!(
        change.label.as_deref(),
        Some("Change\u{2026} Start of the day")
    );

    press_return(&mut w.rt, "budget-day-start-");
    control(&mut w.rt, crate::ui::picker::PANEL);
    key(&mut w.rt, Key::Text("madrid".into()), Mods::default());
    until(&mut w.rt, "Madrid alone in the list", |rt| {
        has_text(rt, MADRID) && !has_text(rt, "Europe/London")
    });
    key(&mut w.rt, Key::Enter, Mods::default());
    until(&mut w.rt, "the zone's review", |rt| {
        frame(&rt.state, Frame::Approvable)
    });
    for words in [
        "All computers",
        "Start of the day",
        "Europe/London",
        MADRID,
        day_start::VERIFY,
    ] {
        assert!(dialog_words(&w.rt, words), "{words}");
    }
    w.no_confirmation();

    press_return(&mut w.rt, "budget-shared-action-");
    let zone = sent(&mut w, 1);
    let before = w.rt.state.settings_reads.calls.as_ref().unwrap().len();
    w.service.reply(zone, Reply::Sample);
    let own = owner(&w.rt.state).unwrap();
    until(&mut w.rt, "the zone saved", |rt| {
        published(&rt.state, own).is_some()
    });
    press_return(&mut w.rt, "budget-results-done");
    // Let a read that started before the answer finish with the old zone.
    // Its result cannot stand in for the one the save calls for.
    let reply = |rt: &mut Runtime<App>, read: &_, saved: &Samples| {
        rt.update(|s, _| {
            crate::source::settings_reads::take_shows(
                &mut s.data,
                read,
                Some(settings::decode_show(saved.here.to_string().as_bytes()).unwrap()),
                Some(settings::decode_show(saved.fleet.to_string().as_bytes()).unwrap()),
            );
        });
    };
    let limits_read = |request: &Request| match request {
        Request::Shows(read) if *read.key() == limits::key() => Some(read.clone()),
        _ => None,
    };
    let earlier = w.rt.state.settings_reads.calls.as_ref().unwrap()[..before]
        .iter()
        .rev()
        .find_map(limits_read);
    if let Some(read) = earlier {
        reply(&mut w.rt, &read, &w.samples);
    }
    let reread = |rt: &Runtime<App>| {
        rt.state.settings_reads.calls.as_ref().unwrap()[before..]
            .iter()
            .find_map(limits_read)
    };
    // The sample driver also asks for the other modules' schemas. Leave
    // one slot free for the fresh settings read, as a real reply does.
    let other =
        w.rt.state
            .data
            .settings_reads
            .levels
            .schemas_reading
            .iter()
            .find(|name| name.as_str() != limits::MODULE)
            .cloned();
    if let Some(module) = other {
        w.rt.update(|s, _| {
            let schema = s
                .data
                .settings
                .schemas
                .get(&module)
                .cloned()
                .unwrap_or_else(|| Err("No settings for this sample".into()));
            crate::source::settings_reads::take_schema(&mut s.data, module, schema);
        });
    }
    until(&mut w.rt, "a fresh read after the shared save", |rt| {
        reread(rt).is_some()
    });
    let read = reread(&w.rt).unwrap();
    let mut saved = w.samples.clone();
    saved.day(3, 12, None);
    saved.shares_zone(MADRID);
    reply(&mut w.rt, &read, &saved);
    text(&mut w.rt, "The day starts at midnight in Europe/Madrid.");
    let sent: Vec<_> = w.publishes().iter().map(payload).collect();
    assert_eq!(sent, [json!({"set":"Europe/Madrid"})]);
    assert_eq!(
        *w.prompts.lock().unwrap(),
        [AppConfirmAction::ApproveGrant {
            targets: AppConfirmTargets::EveryComputer,
            summary: "Start the day of the shared spending limits at midnight in Europe/Madrid"
                .into(),
        }]
    );
}

#[test]
fn picking_the_zone_that_stands_opens_no_review() {
    let mut samples = Samples::new();
    samples.plans_zone(MADRID);
    samples.shares_zone("Europe/London");
    let mut w = page(samples, "Europe/London");
    // The list opens on the shared zone, so Return keeps it.
    press_return(&mut w.rt, "budget-day-start-");
    control(&mut w.rt, crate::ui::picker::PANEL);
    key(&mut w.rt, Key::Enter, Mods::default());
    until(&mut w.rt, "the list closed", |rt| {
        element(rt, |e| e.key.as_deref() == Some(crate::ui::picker::PANEL)).is_none()
    });
    assert!(owner(&w.rt.state).is_none());
    let window = w.rt.state.windows.first_id();
    assert!(w.rt.state.windows.get(window).dialog.is_none());
}

#[test]
fn the_midnight_is_said_once_and_only_where_the_settings_know_it() {
    const RESET: &str = "Daily reset at 00:00 \u{b7} UTC";
    let mut samples = Samples::new();
    samples.plans_zone("UTC");
    let mut w = page(samples, "UTC");
    text(&mut w.rt, "The day starts at midnight in UTC.");
    assert!(!has_text(&w.rt, RESET), "the line over the limits says it");
    let pane = pane(&w.rt);
    button(&mut w.rt, &format!("budget-scope-{pane}-false"));
    text(&mut w.rt, RESET);

    // An older Spending Tracker's settings know no such zone.
    let mut w = page(Samples::new(), "UTC");
    text(&mut w.rt, RESET);
    let line = element(&w.rt, |e| {
        e.key
            .as_deref()
            .is_some_and(|key| key.starts_with("budget-day-start-"))
    });
    assert!(line.is_none());
}

#[test]
fn a_day_that_starts_elsewhere_leads_to_one_midnight_from_either_page() {
    let mut samples = Samples::new();
    samples.plans_zone(MADRID);
    let mut w = page(samples, MADRID);
    others_differ(&mut w);
    let pane = pane(&w.rt);
    text(
        &mut w.rt,
        "Each computer\u{2019}s day starts at midnight in its own time zone.",
    );
    for words in [STUDIO_APART, OFFICE_APART] {
        text(&mut w.rt, words);
    }
    assert_eq!(ways_out(&w.rt).len(), 2, "one beside each");

    // This computer's page has the same way out, and the review it leads to
    // is the one for all computers.
    button(&mut w.rt, &format!("budget-scope-{pane}-false"));
    text(&mut w.rt, STUDIO_APART);
    let ways = ways_out(&w.rt);
    press_return(&mut w.rt, &ways[0]);
    control(&mut w.rt, crate::ui::picker::PANEL);
    key(&mut w.rt, Key::Text("madrid".into()), Mods::default());
    until(&mut w.rt, "Madrid alone in the list", |rt| {
        !has_text(rt, "Europe/London")
    });
    key(&mut w.rt, Key::Enter, Mods::default());
    until(&mut w.rt, "the zone's review", |rt| {
        frame(&rt.state, Frame::Approvable)
    });
    assert!(dialog_words(&w.rt, day_start::TITLE));
    let window = w.rt.state.windows.first_id();
    assert!(crate::panes::analytics::budget_shared::selected(
        &w.rt.state,
        window,
        pane
    ));
}

#[test]
fn a_computer_with_its_own_zone_says_where_to_change_it() {
    let mut samples = Samples::new();
    samples.plans_zone(MADRID);
    samples.shares_zone(MADRID);
    samples.took_zone(json!([
        {"machine_id":STUDIO, "state":"applied_overridden", "result_at_ms":REGISTERED, "revision":1},
        {"machine_id":OFFICE, "state":"pending"},
    ]));
    let mut w = page(samples, MADRID);
    others_differ(&mut w);
    // Office only hasn't answered yet; the shared zone will count there.
    text(&mut w.rt, STUDIO_OWN);
    text(&mut w.rt, &format!("{OFFICE_APART} {}", day_start::WAITING));
    assert!(!has_text(&w.rt, STUDIO_APART));
    assert!(ways_out(&w.rt).is_empty());
}

#[test]
fn the_review_leaves_out_a_computer_that_is_known_to_go_on_in_its_own_zone() {
    let mut samples = Samples::new();
    samples.absent_day();
    samples.plans_zone(MADRID);
    // The zone was shared before, and taken back since.
    samples.took_zone(json!([
        {"machine_id":STUDIO, "state":"applied_overridden", "result_at_ms":REGISTERED, "revision":1},
    ]));
    samples.plans_zone_after(MADRID);
    let mut w = page(samples, MADRID);
    others_differ(&mut w);
    text(&mut w.rt, STUDIO_OWN);
    stage(&mut w.rt);
    review(&mut w.rt);
    ready(&mut w.rt, &w.service);
    assert!(dialog_words(
        &w.rt,
        "The day starts at midnight in Europe/Madrid, on all your computers except Studio, \
         which has its own time zone.",
    ));
}

#[test]
fn a_zone_of_this_computers_own_goes_back_to_the_shared_one() {
    const OWN: &str = "The day starts at midnight in Europe/London on this computer.";
    let mut samples = Samples::new();
    samples.day(2, 12, None);
    samples.plans_zone(MADRID);
    samples.shares_zone(MADRID);
    samples.own_zone("Europe/London");
    let mut w = Window::with_reply(CheckOutcome::Approved, samples);
    counts_in(&mut w, "Europe/London");
    let pane = pane(&w.rt);
    button(&mut w.rt, &format!("budget-scope-{pane}-false"));
    text(&mut w.rt, OWN);
    let restore = control(&mut w.rt, &format!("budget-restore-{pane}-day-start"));
    assert_eq!(
        restore.label.as_deref(),
        Some("Use the shared one\u{2026} Start of the day")
    );

    press_return(&mut w.rt, &format!("budget-restore-{pane}-day-start"));
    for words in [
        "This computer only",
        "Start of the day",
        "Europe/London",
        MADRID,
        day_start::REMOVE_OWN,
        day_start::FOLLOWS,
    ] {
        until(&mut w.rt, words, |rt| dialog_words(rt, words));
    }
    // It asks for the plan of exactly that removal, in this computer's own
    // settings; nothing for all computers leaves.
    let (plan, edit) = zone_plan(&w.rt);
    assert_eq!(
        (edit.layer.as_str(), edit.path.as_str()),
        ("user", limits::TIME_ZONE)
    );
    assert!(matches!(edit.action, ConfigEditAction::Remove { .. }));
    w.no_confirmation();
    answer_zone_plan(&mut w.rt, &plan);
}
