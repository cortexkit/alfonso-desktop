use super::*;
use crate::{
    dialog::{
        Dialog,
        budget::{APPLY, BACK},
    },
    panes::settings::{SpendingPicture, spending_scene},
    screen_tests::{click, labelled, rect_of},
    source::settings_reads::{Request, shared, take_level_plan},
};
use alfonso_core::{
    gate::Gate,
    panes::settings::review::PlanAnswer,
    wire::{
        Link,
        settings::{ShowPair, decode_plan},
    },
};
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};
use std::time::Instant;
use subc_client_rs::ConfigEditAction;

const DAY: &str = "/spend_limits/overall/day_usd";
const MONTH: &str = "/spend_limits/overall/month_usd";

#[track_caller]
fn until(rt: &mut Runtime<App>, mut done: impl FnMut(&Runtime<App>) -> bool) {
    for _ in 0..30 {
        if done(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    assert!(done(rt), "the expected controls or review did not appear");
}

fn window() -> Runtime<App> {
    let mut rt = crate::screen_tests::window_of((1440., 900.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(Instant::now());
        *s.data.link = Link::Connected {
            modules: 5,
            ready: 5,
        };
        spending_scene(s, SpendingPicture::Set);
    });
    until(&mut rt, |rt| {
        rt.state
            .settings_reads
            .calls
            .as_ref()
            .unwrap()
            .iter()
            .any(|request| matches!(request, Request::Shows(read) if *read.key() == limits::key()))
    });
    rt.update(|s, tx| {
        let now = crate::gate::now(s);
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(now);
        super::super::draft_controls::install_pair(s);
    });
    until(&mut rt, |rt| {
        rect_of(rt, &format!("budget-scope-{}-false", pane(&rt.state))).is_some()
    });
    rt
}

fn pane(s: &App) -> u64 {
    budget_edit::pane_of(s, s.windows.first_id()).unwrap()
}

#[track_caller]
fn press(rt: &mut Runtime<App>, key: &str) {
    until(rt, |rt| rect_of(rt, key).is_some());
    let rect = rect_of(rt, key).unwrap();
    click(rt, rect);
}

fn opened(s: &App) -> Option<PlanId> {
    match &*s.windows.get(s.windows.first_id()).dialog {
        Some(Dialog::Budget(opened)) => match &**opened {
            Opened::Restore { plan, .. } => Some(plan.clone()),
            _ => None,
        },
        _ => None,
    }
}

fn start(rt: &mut Runtime<App>) -> PlanId {
    let key = format!("budget-restore-{}-Overall-Day", pane(&rt.state));
    press(rt, &key);
    until(rt, |rt| opened(&rt.state).is_some());
    opened(&rt.state).unwrap()
}

fn answer(rt: &mut Runtime<App>, id: &PlanId) {
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let changes = &mut sample["reply"]["view"]["plan"]["changeset"];
    changes["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!(limits::MODULE);
    changes["fields"] = json!([{
        "module_id": limits::MODULE, "path": DAY,
        "old": {"kind":"value", "value":75}, "old_source":"user",
        "new": {"kind":"value", "value":100}, "new_source":"fleet",
        "apply":"live", "reasons":[]
    }]);
    let plan = decode_plan(sample["reply"].to_string().as_bytes()).unwrap();
    rt.update(|s, _| take_level_plan(&mut s.data, id, PlanAnswer::Plan(plan)));
    until(rt, |rt| rect_of(rt, APPLY).is_some());
}

fn applies(s: &App) -> usize {
    s.settings_reads
        .calls
        .as_ref()
        .unwrap()
        .iter()
        .filter(|request| matches!(request, Request::LevelApply { .. }))
        .count()
}

fn refresh(s: &mut App, change: impl FnOnce(&mut ShowPair)) {
    let (schema, pair) = shared::current_pair(&s.data, &limits::key()).unwrap();
    let (schema, mut pair) = (schema.clone(), pair.clone());
    change(&mut pair);
    shared::install_control_pair(&mut s.data, &limits::key(), schema, pair);
}

#[test]
fn budget_restore_two_overrides_keep_their_own_buttons_even_for_an_equal_value() {
    let mut rt = window();
    let pane = pane(&rt.state);
    let day = format!("budget-restore-{pane}-Overall-Day");
    let month = format!("budget-restore-{pane}-Overall-Month");
    rt.update(|s, _| {
        refresh(s, |pair| {
            let user = pair
                .shown
                .layers
                .iter_mut()
                .find(|l| l.layer == "user")
                .unwrap();
            user.document["spend_limits"]["overall"]["month_usd"] = json!(1000);
            pair.shown.sources.insert(MONTH.into(), "user".into());
        });
        let monthly = preview(s, &Scope::Overall, Span::Month).unwrap();
        assert_eq!((monthly.local(), monthly.shared()), (100_000, 100_000));
        assert_eq!(monthly.other(), (Span::Day, Some(7500)));
    });
    until(&mut rt, |rt| rect_of(rt, &month).is_some());
    let daily = rect_of(&rt, &day).expect("separate daily action");
    let monthly = rect_of(&rt, &month).unwrap();
    assert!(
        daily[1] + daily[3] <= monthly[1],
        "daily {daily:?}, monthly {monthly:?}"
    );
    press(&mut rt, &month);
    until(&mut rt, |rt| opened(&rt.state).is_some());
    let id = opened(&rt.state).unwrap();
    let Some(Own::Limit(going)) = held(&rt.state, &id) else {
        panic!("the review is of a limit");
    };
    assert_eq!(going.span(), Span::Month);
    let paths: Vec<_> = rt
        .state
        .settings_reads
        .calls
        .as_ref()
        .unwrap()
        .iter()
        .filter_map(|r| match r {
            Request::LevelPlan {
                id: sent, edits, ..
            } if sent == &id => Some(edits),
            _ => None,
        })
        .flatten()
        .map(|edit| edit.path.as_str())
        .collect();
    assert_eq!(paths, [MONTH]);
    assert_eq!(applies(&rt.state), 0);
    assert!(rt.state.data.budget_shared.rows.is_empty());
}

#[test]
fn budget_restore_a_changed_then_returned_value_needs_a_fresh_review() {
    let mut rt = window();
    let plan = start(&mut rt);
    answer(&mut rt, &plan);
    assert!(rect_of(&rt, APPLY).is_some(), "ready review");
    for amount in [80, 75] {
        rt.update(|s, _| {
            refresh(s, |pair| {
                let user = pair
                    .shown
                    .layers
                    .iter_mut()
                    .find(|l| l.layer == "user")
                    .unwrap();
                *user.document.pointer_mut(DAY).unwrap() = json!(amount);
                *pair.shown.effective.pointer_mut(DAY).unwrap() = json!(amount);
            })
        });
        crate::screen_tests::settle(&mut rt, 3);
        assert!(
            rect_of(&rt, APPLY).is_none(),
            "Apply is still visible at {amount}"
        );
    }
    rt.update(|s, tx| {
        budget_edit::apply(s, &plan, APPLY, tx);
        assert!(!can_apply(s, &plan));
        assert_eq!(applies(s), 0);
    });
}

#[test]
fn budget_restore_page_uses_only_the_ordinary_plan_and_apply_for_one_period() {
    let mut rt = window();
    let plan = start(&mut rt);
    let requests = rt.state.settings_reads.calls.as_ref().unwrap();
    let edits = requests
        .iter()
        .filter_map(|request| match request {
            Request::LevelPlan { id, edits, .. } if *id == plan => Some(edits.as_slice()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert!(matches!(edits.as_slice(), [[edit]] if edit.path == DAY
        && matches!(edit.action, ConfigEditAction::Remove { .. })));
    assert!(rt.state.data.budget_shared.rows.is_empty());
    assert_eq!(applies(&rt.state), 0);
    answer(&mut rt, &plan);
    press(&mut rt, APPLY);
    assert_eq!(applies(&rt.state), 1);
}

#[test]
fn budget_restore_page_back_and_escape_retire_only_the_local_removal() {
    for escape in [false, true] {
        let mut rt = window();
        let plan = start(&mut rt);
        answer(&mut rt, &plan);
        if escape {
            rt.key(KeyEvent {
                key: Key::Escape,
                mods: Default::default(),
            });
        } else {
            press(&mut rt, BACK);
        }
        until(&mut rt, |rt| opened(&rt.state).is_none());
        assert!(!rt.state.data.settings.drafts.contains_key(&plan.key));
        assert!(!reserved(&rt.state, &plan.key));
        assert_eq!(applies(&rt.state), 0);
    }
}

#[test]
fn budget_restore_displayed_shortcut_rechecks_the_local_amount_before_staging() {
    let mut rt = window();
    rt.update(|s, tx| {
        let shown = preview(s, &Scope::Overall, Span::Day).unwrap();
        refresh(s, |pair| {
            *pair.shown.effective.pointer_mut(DAY).unwrap() = json!(80);
            let user = pair
                .shown
                .layers
                .iter_mut()
                .find(|layer| layer.layer == "user")
                .unwrap();
            *user.document.pointer_mut(DAY).unwrap() = json!(80);
        });
        assert_eq!(
            preview(s, &Scope::Overall, Span::Day).unwrap().local(),
            8000
        );
        assert!(available(s, s.windows.first_id()));
        open(s, pane(s), &shown, tx);
        assert!(
            !s.data.settings.drafts.contains_key(&limits::key()),
            "the old shortcut staged a removal of a different local amount"
        );
        assert!(opened(s).is_none());
    });
}

#[test]
fn budget_restore_apply_rechecks_amount_and_source() {
    for source_only in [false, true] {
        let mut rt = window();
        let plan = start(&mut rt);
        answer(&mut rt, &plan);
        rt.update(|s, tx| {
            assert!(can_apply(s, &plan));
            refresh(s, |pair| {
                if source_only {
                    pair.above.sources.insert(DAY.into(), "default".into());
                }
                let inherited = pair.above.effective.pointer_mut(DAY).unwrap();
                let replacement = if source_only {
                    inherited.clone()
                } else {
                    json!(110)
                };
                *inherited = replacement.clone();
                for show in [&mut pair.shown, &mut pair.above] {
                    let fleet = show
                        .layers
                        .iter_mut()
                        .find(|layer| layer.layer == "fleet")
                        .unwrap();
                    if source_only {
                        fleet.document["spend_limits"]["overall"]
                            .as_object_mut()
                            .unwrap()
                            .remove("day_usd");
                        let default = show
                            .layers
                            .iter_mut()
                            .find(|layer| layer.layer == "default")
                            .unwrap();
                        default.document["spend_limits"]["overall"]["day_usd"] =
                            replacement.clone();
                    } else {
                        *fleet.document.pointer_mut(DAY).unwrap() = replacement.clone();
                    }
                }
            });
            assert_eq!(
                preview(s, &Scope::Overall, Span::Day).map(|p| p.shared()),
                if source_only { None } else { Some(11_000) }
            );
            assert!(
                !can_apply(s, &plan),
                "the reviewed comparison was still actionable with changed evidence"
            );
            budget_edit::apply(s, &plan, APPLY, tx);
            assert_eq!(applies(s), 0);
        });
        rt.key(KeyEvent {
            key: Key::Escape,
            mods: Default::default(),
        });
        until(&mut rt, |rt| opened(&rt.state).is_none());
        assert!(!rt.state.data.settings.drafts.contains_key(&plan.key));
    }
}

#[test]
fn budget_restore_leaves_another_windows_editor_and_draft_untouched() {
    let mut rt = window();
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    until(&mut rt, |rt| !rt.shared_window_keys().is_empty());
    let second_key = rt.shared_window_keys()[0].to_owned();
    rt.with_window(&second_key, |window| {
        window.update(|s, tx| {
            s.open_view("Analytics", tx);
            let second = s.windows.id_of(tx.window_key());
            let pane = budget_edit::pane_of(s, second).unwrap();
            let now = crate::gate::now(s);
            *s.windows.get_mut(second).gate = Gate::settled(now);
            budget_edit::open_row(s, pane, &Scope::Overall, tx);
        });
    })
    .unwrap();
    rt.update(|s, tx| {
        let shown = preview(s, &Scope::Overall, Span::Day).unwrap();
        let ticket = budget_edit::editors(s)
            .editor(&Scope::Overall)
            .unwrap()
            .ticket;
        open(s, pane(s), &shown, tx);
        assert!(opened(s).is_none());
        assert_eq!(
            budget_edit::editors(s)
                .editor(&Scope::Overall)
                .unwrap()
                .ticket,
            ticket
        );
    });
    rt.with_window(&second_key, |window| {
        window.update(|s, tx| {
            let second = s.windows.id_of(tx.window_key());
            let pane = budget_edit::pane_of(s, second).unwrap();
            let ticket = budget_edit::buffer(s, second, &Scope::Overall)
                .unwrap()
                .ticket;
            budget_edit::typed(
                s,
                second,
                &Scope::Overall,
                ticket,
                budget_edit::MONTH,
                "1200".into(),
            );
            budget_edit::done(s, pane, &Scope::Overall, ticket, tx);
        });
    })
    .unwrap();
    let before = rt
        .state
        .data
        .settings
        .drafts
        .get(&limits::key())
        .unwrap()
        .clone();
    assert!(matches!(before.held(), [edit] if edit.path == MONTH
        && matches!(edit.action, EditAction::Set(_))));
    rt.update(|s, tx| {
        let shown = preview(s, &Scope::Overall, Span::Day).unwrap();
        open(s, pane(s), &shown, tx);
        assert!(opened(s).is_none());
        let retained = s.data.settings.drafts.get(&limits::key()).unwrap();
        assert_eq!(retained, &before);
        assert_eq!(applies(s), 0);
    });
}

#[test]
fn budget_restore_view_override_focuses_the_local_row_without_an_edit() {
    let mut rt = window();
    let pane = pane(&rt.state);
    press(&mut rt, &format!("budget-scope-{pane}-true"));
    let label = "View override: All paid usage, daily limit";
    until(&mut rt, |rt| labelled(rt, label).is_some());
    assert!(rect_of(&rt, &format!("analytics-{pane}-budgets-rules")).is_none());
    let action = labelled(&rt, label).unwrap();
    click(&mut rt, action);
    let summary = format!("{}-summary", budgets::row_key(pane, &Scope::Overall));
    until(&mut rt, |rt| {
        rt.elements()
            .iter()
            .any(|e| e.focused && e.key.as_deref() == Some(&summary))
    });
    let s = &rt.state;
    assert!(!selected(s, s.windows.first_id(), pane));
    assert!(budget_edit::editors(s).editors().next().is_none());
    assert!(!s.data.settings.drafts.contains_key(&limits::key()));
}
