//! "Update all…" in a real window: its place on the page, what its dialog
//! asks this computer for, and what a press, a held key, an unsettled or a
//! scripted window sends. This computer's Fonsos and Projects is a stand-in
//! that answers with reviews made up from the recorded ones
//! (`scenes::update_all`), and counts what it was sent.

use std::sync::{Arc, Mutex};

use alfonso_core::panes::catalog::review::update_all as rules;
use alfonso_core::panes::catalog::update::service::{DiscoveryStamp, Freshness, Projection};
use alfonso_core::wire::Op;
use alfonso_core::wire::projects::{kinds, update_check};
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::*;
use crate::dialog::Dialog;
use crate::dialog::one_holder::Held;
use crate::panes::catalog::review::update_all::{
    ACT, BODY_KEY, CANCEL, Opened, READ_ON, UPDATE, details_key, opened, review_key, tick_key,
};
use crate::panes::settings::scenes::update_all::{
    Package, answer, everything, installed, installed_after, listed, mixed, mock_packages,
    scrolling_packages,
};
use crate::panes::settings::updates_page::all_key;
use crate::source::catalog_reads::stand_in_offers;

type Packages = Vec<Package>;

/// This computer's service: every request it was sent, and what its next
/// apply answers.
#[derive(Clone)]
struct Service {
    packages: Arc<Packages>,
    sent: Arc<Mutex<Vec<(Op, Value)>>>,
    apply: Arc<Mutex<Option<CallError>>>,
}

impl Service {
    fn new(packages: Packages) -> Self {
        Self {
            packages: Arc::new(packages),
            sent: Arc::default(),
            apply: Arc::default(),
        }
    }

    fn call(&self, op: Op, body: &[u8]) -> Result<Vec<u8>, CallError> {
        let params: Value = serde_json::from_slice(body).unwrap();
        let count = {
            let mut sent = self.sent.lock().unwrap();
            sent.push((op, params["params"].clone()));
            sent.len()
        };
        let bytes = |value: Value| Ok(serde_json::to_vec(&value).unwrap());
        match op {
            Op::CatalogInstalled => bytes(installed(&self.packages)),
            Op::CatalogReviewCompare => Ok(unchanged_files()),
            Op::CatalogReviewPrepare => {
                Ok(answer(&self.packages, &format!("review-{count}"), body))
            }
            Op::CatalogReviewApply => match self.apply.lock().unwrap().take() {
                Some(error) => Err(error),
                None => bytes(json!({"result": {"state": "applied", "generation": 3,
                    "pin_digest": "0".repeat(64)}})),
            },
            op => panic!("unexpected call {op:?}"),
        }
    }

    fn sent(&self, op: Op) -> Vec<Value> {
        let sent = self.sent.lock().unwrap();
        sent.iter()
            .filter(|(one, _)| *one == op)
            .map(|(_, params)| params.clone())
            .collect()
    }

    fn applies(&self) -> usize {
        self.sent(Op::CatalogReviewApply).len()
    }
}

/// A window `size` big on the Updates page listing `packages`, over
/// `service`, whose input gate has settled.
fn on_page(size: (f32, f32), service: &Service) -> Runtime<App> {
    let mut rt = window_of(size);
    give(&mut rt, listed(&service.packages));
    rt.update(shell_open);
    wait_for(&mut rt, |rt| has(rt, facts::THIS_COMPUTER));
    let mut offered = installed(&service.packages);
    let rows = offered["result"]["packages"].as_array_mut().unwrap();
    for (row, (_, made)) in rows.iter_mut().zip(service.packages.iter()) {
        row["update"] = json!({"version": made.to});
    }
    offered["result"]["updates"] = json!({"checked_at_ms": 700, "complete": true});
    let offered = serde_json::to_vec(&offered).unwrap();
    let list = serde_json::to_vec(&installed(&service.packages)).unwrap();
    let calls = service.clone();
    rt.update(move |s, _| {
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
        let held = &mut *s.data.cloud_catalog;
        held.installed = Some(kinds::Answer::Read(kinds::installed_reply(&list).unwrap()));
        held.fetch = Some(Arc::new(|_| Err("offline".into())));
        held.calls = Some(Arc::new(move |request| {
            calls.call(request.op(), &request.body())
        }));
        let offers = Projection::from_read(
            update_check::installed_reply(&offered).unwrap(),
            DiscoveryStamp {
                generation: 1,
                target: "local:1".into(),
                accepted_read: 1,
            },
            Freshness::Current,
        );
        stand_in_offers(s, |slot| *slot = Some(offers));
    });
    settle(&mut rt, 3);
    crate::gate::take_authorized();
    rt
}

fn dialog(rt: &Runtime<App>) -> Option<&Opened> {
    opened(&rt.state, rt.state.windows.first_id())
}

fn enabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key) && !e.disabled)
}

/// The dialog opened by a press on Update all…, once its button can be
/// pressed.
fn reviewed(size: (f32, f32), service: &Service) -> Runtime<App> {
    let mut rt = on_page(size, service);
    let key = all_key(pane_id(&rt.state));
    hit(&mut rt, &key);
    assert!(dialog(&rt).is_some(), "the dialog opens at once");
    wait_for(&mut rt, |rt| enabled(rt, UPDATE));
    rt.frame(1.);
    rt
}

/// Scrolls the dialog until its part `key` is in sight.
fn bring(rt: &mut Runtime<App>, key: String) {
    // The dialog's frame scrolls its body.
    rt.update(move |_, tx| tx.scroll_into_view_in(BODY_KEY, key));
    settle(rt, 3);
}

/// Whether a group stands under the caption `words`, which is drawn in
/// capitals.
fn captioned(rt: &Runtime<App>, words: &str) -> bool {
    has(rt, &words.to_uppercase())
}

fn names(change: &Value) -> Vec<&str> {
    match &change["change"]["update"] {
        Value::Array(list) => list
            .iter()
            .map(|one| one["name"].as_str().unwrap())
            .collect(),
        one => vec![one["name"].as_str().unwrap()],
    }
}

/// No registry or installation: only replay the exact recorded review. The
/// elapsed time includes the click, reads from memory, layout and redraw, not
/// the Catalog's time to prepare a new review on a person's computer.
#[test]
fn recorded_package_review_opening() {
    use crate::panes::catalog::review;
    for (count, file, case) in [
        (
            1,
            "plugin-update-keeps-access",
            "phone-plugin-update-keeps-access-prepare",
        ),
        (4, "multi-update-direct", "prepare"),
    ] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("fixtures/catalog-review-v2/{file}.json"));
        let rows: Vec<Value> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
        let row = rows.iter().find(|r| r["case"] == case).unwrap();
        let mut request: Value =
            serde_json::from_str(row["request_bytes"].as_str().unwrap()).unwrap();
        let reply = row["reply_bytes"].as_str().unwrap().as_bytes().to_vec();
        let result: Value = serde_json::from_slice(&reply).unwrap();
        let mut inventory = Vec::new();
        let mut updates = Vec::new();
        for package in result["result"]["packages"].as_array().unwrap() {
            let name = package["name"].as_str().unwrap();
            inventory.push(json!({"kind":package["kind"],"name":name,
                "version":package["from_version"],"selected":true,"pinned":true,
                "here":"active","publisher":package["publisher"],
                "used_by":{"agents":[],"projects":[],"computer":[]},
                "update":{"version":package["version"]}}));
            updates.push(PackageUpdate {
                name: name.into(),
                package: name.into(),
                from: package["from_version"].as_str().unwrap().into(),
                to: package["version"].as_str().unwrap().into(),
            });
        }
        assert_eq!(updates.len(), count);
        let body = serde_json::to_vec(&json!({"result":{"packages":inventory,
            "updates":{"checked_at_ms":700,"complete":true}}}))
        .unwrap();
        let offers = Projection::from_read(
            update_check::installed_reply(&body).unwrap(),
            DiscoveryStamp {
                generation: 1,
                target: "local:1".into(),
                accepted_read: 1,
            },
            Freshness::Current,
        );
        let mut rt = window_of((1280., 800.));
        give(
            &mut rt,
            Updates {
                checked_at: None,
                own: Default::default(),
                computer: Section::Known(Computer::default()),
                catalog: Section::Known(updates),
            },
        );
        rt.update(shell_open);
        wait_for(&mut rt, |rt| has(rt, facts::THIS_COMPUTER));
        let calls = Arc::new(Mutex::new(Vec::new()));
        let log = calls.clone();
        rt.update(move |s, _| {
            *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
            let held = &mut *s.data.cloud_catalog;
            held.installed = Some(kinds::Answer::Read(kinds::installed_reply(&body).unwrap()));
            held.fetch = Some(Arc::new(|_| Err("offline".into())));
            held.calls = Some(Arc::new(move |call| match call.op() {
                Op::CatalogInstalled => Ok(body.clone()),
                Op::CatalogReviewCompare if count == 1 => Ok(unchanged_files()),
                Op::CatalogReviewPrepare => {
                    log.lock().unwrap().push(call.params().clone());
                    Ok(reply.clone())
                }
                op => panic!("unexpected call {op:?}"),
            }));
            stand_in_offers(s, |slot| *slot = Some(offers));
        });
        settle(&mut rt, 3);
        let all = all_key(pane_id(&rt.state));
        assert_eq!(rect_of(&rt, &all).is_some(), count > 1);
        let (key, ready) = if count == 1 {
            (button(&rt, Part::Catalog, 0), review::INSTALL)
        } else {
            (all, UPDATE)
        };
        let before = Instant::now();
        hit(&mut rt, &key);
        let opened = before.elapsed();
        if count == 1 {
            assert!(review::opened(&rt.state, rt.state.windows.first_id()).is_some());
        } else {
            assert!(dialog(&rt).is_some());
        }
        wait_for(&mut rt, |rt| enabled(rt, ready));
        let elapsed = before.elapsed();
        if count > 1 {
            request["params"]["accepts"] = json!([
                "flow.growth_text",
                "flow.template_text",
                "package.changelog"
            ]);
        }
        assert_eq!(*calls.lock().unwrap(), [request["params"].clone()]);
        if count > 1 {
            assert!(has(&rt, "Update 4 packages?"));
        }
        println!(
            "REPLAY packages={count} reviews=1 opened={opened:?} actionable={elapsed:?} installs=0"
        );
    }
}

/// The button ends the Catalog heading's line, inside the page, at every
/// size; the rows keep their own.
#[test]
fn the_button_ends_the_catalog_headings_line() {
    for size in SIZES {
        let service = Service::new(everything());
        let mut rt = on_page(size, &service);
        let pane = pane_id(&rt.state);
        assert!(has(&rt, facts::UPDATE_ALL));
        let at = rect_of(&rt, &all_key(pane)).expect("Update all…");
        let first = rect_of(&rt, &piece_key(pane, Part::Catalog, 0)).expect("the first row");
        assert!(at[1] + at[3] <= first[1], "over the list at {size:?}");
        assert!(
            (at[0] + at[2] - (first[0] + first[2])).abs() <= 1.5,
            "{size:?}"
        );
        assert!(rect_of(&rt, &button(&rt, Part::Catalog, 0)).is_some());
        change(&mut rt, listed(&service.packages[..1]));
        wait_for(&mut rt, |rt| rect_of(rt, &all_key(pane)).is_none());
    }
}

#[test]
fn waiting_controls_update_all() {
    let service = Service::new(everything()[..3].to_vec());
    let mut rt = reviewed((1280., 800.), &service);
    rt.update(|s, tx| {
        crate::source::catalog_reads::hold_test_reply(s, Op::CatalogReviewApply);
        crate::ui::focus(tx, UPDATE);
    });
    settle(&mut rt, 3);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        UPDATE,
        |_| service.applies() == 1,
        |rt| rt.update(|s, _| crate::source::catalog_reads::release_test_reply(s)),
        |rt| has(rt, rules::UPDATING),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(service.applies(), 1);
}

/// One press on Update: one operation at the gate that names every package
/// with both its versions, and one apply. The rows then say how each stands
/// on this computer.
#[test]
fn one_press_updates_every_package_once() {
    let service = Service::new(everything()[..9].to_vec());
    let mut rt = reviewed((1280., 800.), &service);
    assert!(
        rt.state
            .window_holds(&Held::CatalogUpdates, rt.state.windows.first_id())
    );
    assert!(has(&rt, "Update 9 packages?") && has(&rt, "Update all 9"));
    let prepares = service.sent(Op::CatalogReviewPrepare);
    assert_eq!(prepares.len(), 1);
    assert_eq!(names(&prepares[0]).len(), 9);
    let at = rect_of(&rt, UPDATE).unwrap();
    click(&mut rt, at);
    settle(&mut rt, 3);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "catalog.review_apply");
    for (_, made) in service.packages.iter() {
        for part in [made.package, made.from, made.to] {
            assert!(passed[0].target.contains(part), "{part}");
        }
    }
    assert_eq!(service.applies(), 1);
    wait_for(&mut rt, |rt| has(rt, rules::UPDATING));
    assert!(!has(&rt, rules::UPDATED));
    bring(&mut rt, "update-all-last".into());
    assert!(has(&rt, rules::OTHERS));
    // The service's change reaches this computer's own list a moment later.
    let after = serde_json::to_vec(&installed_after(&service.packages, 1)).unwrap();
    rt.update(move |s, _| {
        crate::shown::Shown::apply(&mut s.data.cloud_catalog, |held| {
            let list = alfonso_core::wire::projects::review::readiness(&after);
            held.readiness_here = Some(list.map_err(|_| ()));
            true
        });
    });
    wait_for(&mut rt, |rt| {
        has(rt, rules::UPDATED) && has(rt, rules::UPDATING)
    });
    assert!(rect_of(&rt, UPDATE).is_none());
    assert_eq!(service.applies(), 1);
}

/// A held Return, a window not yet settled and one a script drives each
/// send nothing.
#[test]
fn a_press_that_is_not_the_persons_sends_nothing() {
    for refusing in ["held", "unsettled", "scripted"] {
        let service = Service::new(everything()[..3].to_vec());
        let mut rt = reviewed((980., 640.), &service);
        if refusing == "held" {
            rt.update(|_, tx| crate::ui::focus(tx, UPDATE));
            wait_for(&mut rt, |rt| focused(rt, UPDATE));
            let enter = KeyEvent {
                key: Key::Enter,
                mods: Mods::default(),
            };
            rt.physical_key_input(
                PhysicalInput::Key {
                    key: PhysicalKeyCode::Enter,
                    mods: Mods::default(),
                    text: None,
                    consumed_mods: Mods::default(),
                    pressed: true,
                    repeat: true,
                },
                enter,
                None,
            );
        } else {
            rt.update(move |s, _| {
                let gate = &mut *s.windows.first_mut().gate;
                if refusing == "scripted" {
                    gate.look_only();
                } else {
                    gate.unsettle();
                }
            });
            let at = rect_of(&rt, UPDATE).unwrap();
            click(&mut rt, at);
        }
        settle(&mut rt, 3);
        assert_eq!(service.applies(), 0, "{refusing}");
        assert!(crate::gate::take_authorized().is_empty(), "{refusing}");
    }
}

/// Open the dialog, untick a package, read details and approve using only
/// the keyboard. Return on the dialog itself never approves.
#[test]
fn the_keyboard_reaches_every_control_and_return_updates_only_from_its_button() {
    let service = Service::new(mixed());
    let mut rt = on_page((980., 640.), &service);
    let all = all_key(pane_id(&rt.state));
    tab_to(&mut rt, &all);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| enabled(rt, UPDATE));
    push(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(service.applies(), 0);
    let plugin = "@cortexkit/plugin-issue-tracker";
    let tick = tick_key(plugin);
    let details = details_key(plugin);
    tab_to(&mut rt, &tick);
    push(&mut rt, Key::Text(" ".into()));
    wait_for(&mut rt, |rt| enabled(rt, UPDATE) && has(rt, "Update 6"));
    tab_to(&mut rt, &details);
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| captioned(rt, "Changes to plugin actions"));
    push(&mut rt, Key::Text(" ".into()));
    wait_for(&mut rt, |rt| !captioned(rt, "Changes to plugin actions"));
    for key in [&*review_key("@cortexkit/flow-morning-mail"), CANCEL, UPDATE] {
        tab_to(&mut rt, key);
        settle(&mut rt, 3);
        let at = rect_of(&rt, key).unwrap();
        assert!(
            at[1] >= 0. && at[1] + at[3] <= 640.,
            "{key} is in sight: {at:?}"
        );
    }
    push(&mut rt, Key::Enter);
    settle(&mut rt, 3);
    assert_eq!(service.applies(), 1);
    let last = service.sent(Op::CatalogReviewPrepare).pop().unwrap();
    assert!(!names(&last).contains(&plugin));

    let service = Service::new(mixed());
    let mut rt = reviewed((980., 640.), &service);
    push(&mut rt, Key::Escape);
    settle(&mut rt, 4);
    assert!(rt.state.windows.first().dialog.is_none());
    assert_eq!(service.applies(), 0);
    assert_eq!(shown_page(&rt), Page::Updates);
}

/// A pointer can disclose the details without touching the tick. Removing the
/// tick prepares a new review, but doesn't approve anything or move the row.
#[test]
fn a_tick_reviews_the_new_set_before_it_can_be_approved() {
    const PLUGIN: &str = "@cortexkit/plugin-issue-tracker";
    let service = Service::new(mixed());
    let mut rt = reviewed((1280., 800.), &service);
    assert!(has(&rt, "Update all 7"));
    hit(&mut rt, &details_key(PLUGIN));
    wait_for(&mut rt, |rt| captioned(rt, "Changes to plugin actions"));
    hit(&mut rt, &details_key(PLUGIN));
    wait_for(&mut rt, |rt| !captioned(rt, "Changes to plugin actions"));
    bring(&mut rt, review_key("@cortexkit/flow-morning-mail"));
    assert!(captioned(&rt, rules::LEFT_OUT));
    bring(&mut rt, tick_key(PLUGIN));
    let last = service.sent(Op::CatalogReviewPrepare).pop().unwrap();
    assert!(names(&last).contains(&PLUGIN));
    hit(&mut rt, &tick_key(PLUGIN));
    wait_for(&mut rt, |rt| has(rt, "Update 6") && enabled(rt, UPDATE));
    let last = service.sent(Op::CatalogReviewPrepare).pop().unwrap();
    assert_eq!(names(&last).len(), 6);
    assert!(!names(&last).contains(&PLUGIN));
    assert_eq!(service.applies(), 0, "a tick approves nothing");
    let ticked = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(tick_key(PLUGIN).as_str()))
        .unwrap();
    assert_eq!(ticked.role, "checkbox");
    assert_eq!(
        ticked.label.as_deref(),
        Some("Include Issue tracker, 1.6.0 → 1.7.0")
    );
}

#[test]
fn a_marked_row_out_of_view_keeps_update_off_even_after_jumping_to_the_end() {
    let service = Service::new(scrolling_packages());
    let mut rt = on_page((980., 570.), &service);
    let all = all_key(pane_id(&rt.state));
    hit(&mut rt, &all);
    wait_for(&mut rt, |rt| rect_of(rt, READ_ON).is_some());
    assert!(!enabled(&rt, UPDATE));
    let update = rect_of(&rt, UPDATE).unwrap();
    click(&mut rt, update);
    assert_eq!(service.applies(), 0);

    rt.update(|_, tx| tx.scroll_to_bottom_instant(BODY_KEY));
    settle(&mut rt, 3);
    assert!(!enabled(&rt, UPDATE), "the jump skipped some marked rows");
    assert!(rt.accessibility_action(READ_ON, rune::accesskit::Action::Focus, None));
    wait_for(&mut rt, |rt| focused(rt, READ_ON));
    for _ in 0..8 {
        if enabled(&rt, UPDATE) {
            break;
        }
        push(&mut rt, Key::Enter);
    }
    wait_for(&mut rt, |rt| enabled(rt, UPDATE));
    assert_eq!(service.applies(), 0);
    assert!(has(
        &rt,
        "With Update all, you allow what’s marked “Can do more”."
    ));
}

#[test]
fn the_six_package_review_shows_template_notes_and_simple_publisher_previews() {
    let service = Service::new(mock_packages());
    let mut rt = reviewed((1280., 860.), &service);
    let package = "@cortexkit/flow-github-ci-failures";
    assert!(has(&rt, "Update all 6"));
    assert!(has(&rt, "Finished items leave the board after a day."));
    assert!(has(
        &rt,
        "Can do more  You can now watch for failed GitHub checks without setting an end date. Existing watches keep their end dates."
    ));
    assert!(!has(&rt, "The automation template changed."));
    hit(&mut rt, &details_key(package));
    wait_for(&mut rt, |rt| has(rt, "The automation template changed."));
    assert!(has(&rt, "What’s new"));
    assert_eq!(service.sent(Op::CatalogReviewPrepare).len(), 1);
}

#[test]
fn update_all_setup_offer_keeps_the_ticked_package_without_resending() {
    use crate::dialog::setup::operator_prompt_scenes as setup;
    const OFFER: &str = "catalog-update-all-setup-operator-prompt";
    const PLUGIN: &str = "@cortexkit/plugin-issue-tracker";
    for reason in ["setup_required", "timeout"] {
        let service = Service::new(mixed());
        *service.apply.lock().unwrap() = Some(CallError::Module(
            serde_json::from_value(json!({
                "code": "operator_presence_unavailable", "message": "Verification unavailable",
                "detail": {"reason": reason}
            }))
            .unwrap(),
        ));
        let mut rt = reviewed((1280., 800.), &service);
        rt.update(|s, _| setup::service_setup_required(s));
        hit(&mut rt, UPDATE);
        wait_for(&mut rt, |_| service.applies() == 1);
        if reason == "timeout" {
            wait_for(&mut rt, |rt| has(rt, rules::TIMED_OUT));
            assert!(rect_of(&rt, OFFER).is_none());
        } else {
            wait_for(&mut rt, |rt| rect_of(rt, OFFER).is_some());
            setup::visit_sheet(&mut rt, OFFER);
            rt.update(|s, _| setup::service_ready(s));
            wait_for(&mut rt, |rt| {
                rect_of(rt, OFFER).is_none() && has(rt, "Update all 7") && enabled(rt, UPDATE)
            });
            let last = service.sent(Op::CatalogReviewPrepare).pop().unwrap();
            assert!(names(&last).contains(&PLUGIN));
        }
        assert_eq!(service.applies(), 1);
    }
}

/// Review update… beside a package left out closes the dialog and opens
/// that package's own review.
#[test]
fn a_package_left_out_opens_its_own_review() {
    const FLOW: &str = "@cortexkit/flow-morning-mail";
    let service = Service::new(mixed());
    let mut rt = reviewed((1280., 800.), &service);
    bring(&mut rt, review_key(FLOW));
    hit(&mut rt, &review_key(FLOW));
    wait_for(&mut rt, |rt| {
        matches!(
            &*rt.state.windows.first().dialog,
            Some(Dialog::CatalogReview(_))
        )
    });
    wait_for(&mut rt, |rt| {
        has(
            rt,
            "No release notes are available. See Details to compare files.",
        )
    });
    assert!(service.sent(Op::CatalogReviewCompare).is_empty());
    hit(&mut rt, "catalog-update-details");
    hit(&mut rt, "catalog-review-compare");
    wait_for(&mut rt, |rt| has(rt, "The Catalog listed no file changes."));
    let last = service.sent(Op::CatalogReviewPrepare).pop().unwrap();
    assert_eq!(names(&last), [FLOW]);
    let comparisons = service.sent(Op::CatalogReviewCompare);
    assert_eq!(comparisons.len(), 1);
    assert_eq!(comparisons[0]["package"], FLOW);
    assert_eq!(service.applies(), 0);
}

/// The dialog closed while the confirmation was up, and its answer was lost:
/// Update all… shows that approval again, sends no second one, and only
/// Check status asks how it ended.
#[test]
fn a_lost_answer_is_shown_again_and_never_sent_again() {
    let service = Service::new(everything()[..3].to_vec());
    *service.apply.lock().unwrap() = Some(CallError::OutcomeUnknown("timed out".into()));
    let mut rt = reviewed((1280., 800.), &service);
    hit(&mut rt, UPDATE);
    push(&mut rt, Key::Escape);
    settle(&mut rt, 4);
    assert!(rt.state.windows.first().dialog.is_none());
    let prepares = service.sent(Op::CatalogReviewPrepare).len();
    let key = all_key(pane_id(&rt.state));
    rt.frame(1.);
    hit(&mut rt, &key);
    wait_for(&mut rt, |rt| rect_of(rt, ACT).is_some());
    assert!(dialog(&rt).unwrap().dialog.attempt_key().is_some());
    assert_eq!(service.sent(Op::CatalogReviewPrepare).len(), prepares);
    assert_eq!(service.applies(), 1);
}
