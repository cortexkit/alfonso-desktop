use std::sync::mpsc::{Sender, channel};

use super::{retry::collect_answers, service::Reply, *};

fn enter() -> KeyEvent {
    KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    }
}

pub(super) fn notify(w: &Window, module: &str) {
    let event = settings::decode_watch(
        &serde_json::to_vec(&json!({
            "event":"change", "module_id":module, "status":"adopted",
        }))
        .unwrap(),
    )
    .unwrap()
    .unwrap();
    w.rt.state
        .live
        .as_ref()
        .unwrap()
        .queue_for_test(move |data| {
            crate::source::settings_reads::take_watch(data, event);
        });
}

pub(super) fn pause_check(w: &mut Window) -> Sender<()> {
    let (release, waiting) = channel();
    let waiting = Mutex::new(waiting);
    let prompts = w.prompts.clone();
    w.rt.update(|s, _| {
        s.data.approval_keys.store.check_in_memory = Some(Arc::new(move |action| {
            prompts.lock().unwrap().push(action);
            match waiting.lock().unwrap().recv_timeout(Duration::from_secs(8)) {
                Ok(()) => CheckOutcome::Approved,
                Err(_) => CheckOutcome::CancelledOrDeclined,
            }
        }));
    });
    release
}

pub(super) fn start_check(w: &mut Window, apply: &str) {
    Input::Assistive.press(&mut w.rt, apply);
    until(&mut w.rt, "the started approval check", |rt| {
        frame(&rt.state, Frame::Signing) && !w.prompts.lock().unwrap().is_empty()
    });
    w.check_prompt();
}

pub(super) fn invalidated(s: &App) -> bool {
    use super::super::super::Action;
    owner(s).and_then(|own| view(s, own)).is_some_and(|v| {
        v.frame == Frame::Stale("The review is no longer current.")
            && matches!(v.enabled, Some((Action::Compare, _)))
    })
}

fn finish_check(w: &mut Window, release: Sender<()>) {
    release.send(()).unwrap();
    collect_answers(&mut w.rt, 1);
    w.rt.frame(0.);
    w.check_prompt();
    assert_prepared(w);
}

#[test]
fn shared_budget_race_hover_hold_and_repeat_do_not_approve_an_extra_write() {
    let mut w = Window::new(CheckOutcome::Approved);
    let apply = w.open_review();
    let release = pause_check(&mut w);
    let [x, y, width, height] = rect_of(&w.rt, &apply).unwrap();
    let (x, y) = (x + width / 2., y + height / 2.);
    w.rt.pointer_move(x, y);
    w.rt.frame(0.);
    w.no_confirmation();
    w.rt.pointer_down(x, y);
    w.rt.frame(0.);
    w.no_confirmation();
    w.rt.pointer_up(x, y);
    until(&mut w.rt, "one check after release", |rt| {
        frame(&rt.state, Frame::Signing) && !w.prompts.lock().unwrap().is_empty()
    });
    for _ in 0..2 {
        w.rt.repeat_key(enter());
        let _ =
            w.rt.accessibility_action(&apply, accesskit::Action::Click, None);
        click(&mut w.rt, [x, y, 0., 0.]);
    }
    release.send(()).unwrap();
    until(&mut w.rt, "one publication", |_| {
        w.service
            .calls()
            .iter()
            .any(|r| r.operation() == "fleet.setting_publish")
    });
    w.service.answer_publish();
    until(&mut w.rt, "publication confirmed", |rt| {
        frame(&rt.state, Frame::Published)
    });
    w.check_prompt();
    assert_eq!(
        w.service
            .calls()
            .iter()
            .filter(|r| r.operation() == "fleet.setting_publish")
            .count(),
        1
    );
}

#[test]
fn shared_budget_race_held_apply_does_not_survive_the_same_pair_refresh() {
    let mut w = Window::new(CheckOutcome::Approved);
    let apply = w.open_review();
    assert!(w.rt.accessibility_action(&apply, accesskit::Action::Focus, None));
    w.rt.repeat_key(enter());
    w.rt.key_up(enter());
    w.rt.frame(0.);
    w.no_confirmation();
    w.rt.key(enter());
    w.rt.frame(0.);
    assert!(
        w.rt.state
            .data
            .approval_keys
            .shared_reviews
            .active
            .values()
            .next()
            .unwrap()
            .held
            .is_some()
    );

    let before = w.service.calls().len();
    w.service.hold_pair(true);
    notify(&w, limits::MODULE);
    until(
        &mut w.rt,
        "the review waiting for three fresh comparison reads",
        |rt| {
            frame(&rt.state, Frame::Checking)
                && w.service.calls()[before..]
                    .iter()
                    .filter(|r| matches!(r.operation(), "config.schema" | "config.show"))
                    .count()
                    == 3
        },
    );
    w.service.hold_pair(false);
    for (i, request) in w.service.calls().into_iter().enumerate().skip(before) {
        if matches!(request.operation(), "config.schema" | "config.show") {
            w.service.reply(i, Reply::Sample);
        }
    }
    let fresh = ready(&mut w.rt, &w.service);
    assert_ne!(fresh, apply);
    assert!(w.rt.accessibility_action(&fresh, accesskit::Action::Focus, None));
    w.rt.key_up(enter());
    w.rt.frame(0.);
    w.no_confirmation();
}

#[test]
fn shared_budget_race_unrelated_notice_leaves_the_comparison_approvable() {
    let mut w = Window::new(CheckOutcome::Approved);
    let apply = w.open_review();
    notify(&w, "unrelated-module");
    w.rt.frame(0.);
    assert!(frame(&w.rt.state, Frame::Approvable));
    assert_eq!(
        control(&mut w.rt, "budget-shared-action-").key.as_deref(),
        Some(apply.as_str())
    );
    w.no_confirmation();
    assert_prepared(&w);
    Input::Assistive.press(&mut w.rt, &apply);
    until(
        &mut w.rt,
        "the original comparison sent on a new press",
        |_| {
            w.service
                .calls()
                .iter()
                .any(|r| r.operation() == "fleet.setting_publish")
        },
    );
    w.check_prompt();
}

#[test]
fn shared_budget_race_late_check_is_discarded_after_script_cover_or_owner_loss() {
    use crate::dialog::{self, Confirmation, Dialog};

    for interruption in ["script", "cover", "window closed"] {
        let mut w = Window::new(CheckOutcome::Approved);
        let release = pause_check(&mut w);
        if interruption == "window closed" {
            crate::windows::let_tests_open_windows();
            w.rt.update(crate::windows::new_window);
            w.rt.frame(0.);
        }
        let apply = w.open_review();
        start_check(&mut w, &apply);
        let own = owner(&w.rt.state).unwrap();
        if interruption == "window closed" {
            let other = w.rt.shared_window_keys()[0].to_owned();
            in_window(&mut w.rt, Some(&other), |rt| {
                rt.update(|s, _| crate::placement::forget_window(s, crate::state::FIRST));
                finish_check_in_window(rt, release);
                assert!(owner(&rt.state).is_none());
            });
            assert_prepared(&w);
            continue;
        }
        w.rt.update(|s, tx| match interruption {
            "script" => s.windows.get_mut(tx.window_key()).gate.look_only(),
            "cover" => {
                s.cover_with_reader(
                    own.window,
                    Dialog::Confirm(Confirmation {
                        title: "A different confirmation".into(),
                        detail: "The shared review is underneath this dialog.".into(),
                        cancel: "Back",
                        confirm: "Continue",
                        action: Box::new(|_, _| {}),
                    }),
                    None,
                );
                dialog::close(s, tx);
            }
            _ => unreachable!(),
        });
        finish_check(&mut w, release);
        assert!(published(&w.rt.state, own).is_none(), "{interruption}");
    }
}

fn finish_check_in_window(rt: &mut Runtime<App>, release: Sender<()>) {
    release.send(()).unwrap();
    collect_answers(rt, 1);
    rt.frame(0.);
}

#[test]
fn shared_budget_race_registration_read_cancels_the_check_even_without_a_frame_between_updates() {
    for in_one_drain in [false, true] {
        let mut w = Window::new(CheckOutcome::Approved);
        let apply = w.open_review();
        let release = pause_check(&mut w);
        start_check(&mut w, &apply);
        let fingerprint = w.fingerprint.clone();
        if in_one_drain {
            w.rt.state
                .live
                .as_ref()
                .unwrap()
                .queue_for_test(move |data| {
                    let ticket = begin_registration_read(data);
                    finish_registration_read(data, &ticket, fingerprint);
                });
        } else {
            let mut ticket = None;
            w.rt.update(|s, _| ticket = Some(begin_registration_read(&mut s.data)));
            w.rt.frame(0.);
            assert!(invalidated(&w.rt.state));
            w.rt.update(|s, _| {
                finish_registration_read(&mut s.data, &ticket.unwrap(), fingerprint)
            });
        }
        finish_check(&mut w, release);
        assert!(invalidated(&w.rt.state));
    }
}

#[test]
fn shared_budget_race_editing_back_to_the_current_amount_leaves_nothing_to_review() {
    let mut w = Window::new(CheckOutcome::Approved);
    show_shared(&mut w.rt);
    w.capture_delivery_baseline(1);
    stage(&mut w.rt);
    let old = control(&mut w.rt, "budget-shared-review-").key.unwrap();
    set_day(&mut w.rt, "12");
    until(&mut w.rt, "the reverted draft removed", |rt| {
        rect_of(rt, &old).is_none()
    });
    assert!(
        !w.rt
            .accessibility_action(&old, accesskit::Action::Click, None)
    );
    assert!(
        element(&w.rt, |e| e
            .key
            .as_deref()
            .is_some_and(|k| k.starts_with("budget-shared-review-")))
        .is_none()
    );
    assert!(owner(&w.rt.state).is_none());
    w.no_confirmation();
    assert_eq!(w.service.calls().len(), w.before_review);
}
