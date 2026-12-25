//! The review of a change made in a settings file outside the app, pressed
//! as a person presses it: Approve and Undo the changes each pass the input
//! gate, once, for exactly the plan shown; the watch reads the change when a
//! module's row names one; and Return on the title bar's Approvals row opens
//! Settings on the review.

use alfonso_core::gate::Gate;
use alfonso_core::model::AskKind;
use alfonso_core::panes::settings::file_change::{self as rules, Act, Answer, Origin, Read};
use alfonso_core::wire::settings::decode_watch;
use alfonso_core::wire::settings::file_change::RefusedFile;

use super::edits::{enter, wait_for};
use super::*;
use crate::dialog::Dialog;
use crate::source::settings_waiting::{Request as Call, take_answer, take_read, take_watch};

/// A linked window with no other approval waiting, the change read, and a
/// stand-in for the connection that records what would be sent.
fn waiting_window() -> Runtime<App> {
    waiting_in(window())
}

fn waiting_in(mut rt: Runtime<App>) -> Runtime<App> {
    rt.update(|s, _| {
        s.settings_waiting.calls = Some(Vec::new());
        linked(s);
        s.model
            .asks
            .retain(|ask| ask.kind == AskKind::Ask && ask.hire.is_none());
        s.data.device_approvals.landed(Ok((Vec::new(), Vec::new())));
        crate::panes::settings::waiting_change_scene(s, false);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt
}

fn writes(rt: &Runtime<App>) -> Vec<rules::Request> {
    rt.state
        .settings_waiting
        .calls
        .as_deref()
        .unwrap()
        .iter()
        .filter_map(|call| match call {
            Call::Write(request) => Some(request.clone()),
            _ => None,
        })
        .collect()
}

fn review(rt: &mut Runtime<App>) {
    rt.update(file_change::open);
    wait_for(rt, |rt| rect_of(rt, file_change::APPROVE).is_some());
}

fn operation(rt: &Runtime<App>, act: Act) -> alfonso_core::gate::Operation {
    rt.state
        .data
        .settings_waiting
        .waiting
        .operation(act)
        .expect("the review offers it")
}

fn raised_under_a_press(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s)));
}

fn settled(rt: &mut Runtime<App>) {
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let _ = crate::gate::take_authorized();
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| !e.exiting && e.key.as_deref() == Some(key))
}

#[test]
fn settings_file_change_approve_passes_the_gate_once_for_the_plan_shown() {
    let mut rt = waiting_window();
    review(&mut rt);
    let approve = operation(&rt, Act::Approve);
    raised_under_a_press(&mut rt);
    enter(&mut rt, file_change::APPROVE);
    assert!(
        writes(&rt).is_empty(),
        "a press the gate refuses sends nothing"
    );
    settled(&mut rt);
    enter(&mut rt, file_change::APPROVE);
    let sent = rules::Request {
        act: Act::Approve,
        digest: approve.target.clone(),
    };
    assert_eq!(writes(&rt), std::slice::from_ref(&sent));
    assert_eq!(crate::gate::take_authorized(), [approve]);
    wait_for(&mut rt, |rt| shows(rt, file_change::WAITING));
    // While the computer's check waits, Command-Return sends nothing more.
    press(
        &mut rt,
        Key::Enter,
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert_eq!(writes(&rt).len(), 1);
    rt.update(|s, _| take_answer(&mut s.data, &sent, Answer::Done));
    wait_for(&mut rt, |rt| rt.state.windows.first().dialog.is_none());
    assert!(
        rt.state.data.settings_waiting.waiting.approval().is_none(),
        "an approved change leaves the Approvals list"
    );
}

#[test]
fn settings_file_change_withdrawn_while_open_cannot_be_approved_by_shortcut() {
    let mut rt = waiting_window();
    review(&mut rt);
    assert!(shows(&rt, file_change::APPROVE) && shows(&rt, file_change::UNDO));
    rt.update(|s, _| crate::source::settings_waiting::recheck(s));
    let serial = |rt: &Runtime<App>| {
        rt.state
            .settings_waiting
            .calls
            .as_ref()
            .unwrap()
            .iter()
            .rev()
            .find_map(|call| match call {
                Call::Status { serial, .. } => Some(*serial),
                _ => None,
            })
    };
    wait_for(&mut rt, |rt| serial(rt).is_some());
    let read = serial(&rt).unwrap();
    rt.update(|s, _| take_read(&mut s.data, read, Read::Nothing));
    settled(&mut rt);
    press(
        &mut rt,
        Key::Enter,
        Mods {
            cmd: true,
            ..Mods::default()
        },
    );
    assert!(writes(&rt).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    wait_for(&mut rt, |rt| has(rt, rules::gone_words()));
    assert!(!shows(&rt, file_change::APPROVE) && !shows(&rt, file_change::UNDO));
}

/// The list grows while a press is under way. The press began on a button of
/// the list the person saw, so letting go sends nothing, neither for that
/// list nor for the new one. The next press is for the new list.
#[test]
fn settings_file_change_that_grew_under_a_press_needs_a_press_of_its_own() {
    for (act, control) in [
        (Act::Approve, file_change::APPROVE),
        (Act::Undo, file_change::UNDO),
    ] {
        // So low that the review fills it, and its buttons stay where they
        // are when the list grows.
        let mut rt = waiting_in(window_of((1200., 560.)));
        rt.update(|s, _| crate::panes::settings::fonsos_change_scene(s));
        review(&mut rt);
        settled(&mut rt);
        let old = operation(&rt, act);
        let [x, y, w, h] = rect_of(&rt, control).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.frame(0.);
        rt.update(|s, _| {
            crate::shown::Shown::apply(&mut s.data.settings_waiting, |inbox| {
                inbox.waiting.recheck();
                let serial = inbox.waiting.begin_read().expect("no read is under way");
                let plan = crate::panes::settings::fonsos_change_plan(true);
                let change = inbox.waiting.change().expect("a change waits");
                let origin = Origin {
                    came_in: Some(1),
                    ..change.origin.clone()
                };
                inbox
                    .waiting
                    .read_told(serial, Read::Plan(Box::new(plan)), origin)
            });
        });
        wait_for(&mut rt, |rt| shows(rt, file_change::CAME_IN));
        assert!(has(&rt, "1 more change came in. Please look again."));
        let new = operation(&rt, act);
        assert_ne!(old.target, new.target);
        // The button stands where it stood: only the list changed.
        let [bx, by, bw, bh] = rect_of(&rt, control).unwrap();
        assert!((bx..bx + bw).contains(&x) && (by..by + bh).contains(&y));
        rt.pointer_up(x, y);
        settle(&mut rt, 3);
        assert!(writes(&rt).is_empty(), "{act:?} began on the old list");
        assert!(crate::gate::take_authorized().is_empty());

        settled(&mut rt);
        enter(&mut rt, control);
        assert_eq!(
            writes(&rt),
            [rules::Request {
                act,
                digest: new.target.clone()
            }]
        );
        assert_eq!(crate::gate::take_authorized(), [new]);
    }
}

#[test]
fn settings_file_change_undo_passes_the_gate_and_says_why_a_file_was_left() {
    let mut rt = waiting_window();
    review(&mut rt);
    let undo = operation(&rt, Act::Undo);
    assert_eq!(undo.kind, "config.revert");
    raised_under_a_press(&mut rt);
    enter(&mut rt, file_change::UNDO);
    assert!(
        writes(&rt).is_empty(),
        "a press the gate refuses sends nothing"
    );
    settled(&mut rt);
    enter(&mut rt, file_change::UNDO);
    let sent = rules::Request {
        act: Act::Undo,
        digest: undo.target.clone(),
    };
    assert_eq!(writes(&rt), std::slice::from_ref(&sent));
    assert_eq!(crate::gate::take_authorized(), [undo]);
    rt.update(|s, _| {
        take_answer(
            &mut s.data,
            &sent,
            Answer::Files(vec![RefusedFile {
                path: "/Users/example/.config/cortexkit/magic-context.jsonc".into(),
                code: Some("config_changed_since_review".into()),
                message: "the user file changed since planning".into(),
            }]),
        )
    });
    wait_for(&mut rt, |rt| {
        has(
            rt,
            "magic-context.jsonc: the user file changed since planning",
        ) && shows(rt, file_change::REVIEW_AGAIN)
    });
    assert!(!shows(&rt, file_change::UNDO) && !shows(&rt, file_change::APPROVE));
    // The refusal read the change again; Return, wherever the keyboard is,
    // shows what that read finds, here the same change to try again.
    let serial = rt
        .state
        .settings_waiting
        .calls
        .as_deref()
        .unwrap()
        .iter()
        .rev()
        .find_map(|call| match call {
            Call::Status { serial, .. } => Some(*serial),
            _ => None,
        })
        .expect("the refusal reads the change again");
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| has(rt, rules::READING));
    rt.update(|s, _| {
        take_read(
            &mut s.data,
            serial,
            Read::Plan(Box::new(crate::panes::settings::waiting_change_plan(false))),
        )
    });
    wait_for(&mut rt, |rt| shows(rt, file_change::UNDO));
    assert_eq!(operation(&rt, Act::Undo).target, sent.digest);
}

#[test]
fn settings_file_change_return_on_its_approvals_row_opens_settings_on_the_review() {
    let mut rt = waiting_window();
    assert_ne!(
        rt.state.view_of(crate::state::FIRST).id,
        crate::views::SETTINGS_PLACE
    );
    rt.update(|s, tx| crate::approvals_panel::toggle(s, true, tx));
    let digest = operation_target(&rt);
    wait_for(&mut rt, |rt| {
        shows(rt, &format!("approval-settings-{digest}"))
    });
    push(&mut rt, Key::Enter);
    wait_for(&mut rt, |rt| {
        matches!(
            rt.state.windows.first().dialog.as_ref(),
            Some(Dialog::SettingsChange)
        ) && shows(rt, file_change::APPROVE)
    });
    assert_eq!(
        rt.state.view_of(crate::state::FIRST).id,
        crate::views::SETTINGS_PLACE
    );
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module("magic-context".into())
    );
}

fn operation_target(rt: &Runtime<App>) -> String {
    rt.state
        .data
        .settings_waiting
        .waiting
        .approval()
        .expect("a change waits")
        .digest
        .clone()
}

#[test]
fn settings_file_change_watch_reads_the_status_when_a_row_names_a_change() {
    let mut rt = window();
    rt.update(|s, _| {
        s.settings_waiting.calls = Some(Vec::new());
        linked(s);
    });
    settle(&mut rt, 3);
    let calls = |rt: &Runtime<App>| rt.state.settings_waiting.calls.clone().unwrap();
    assert_eq!(
        calls(&rt),
        [Call::Watch],
        "the watch opens with Settings closed"
    );
    let event = |pending: Option<&str>| {
        let mut row = json!({"module_id": "magic-context", "status": "adopted", "gated": true});
        if let Some(digest) = pending {
            row["pending_plan"] = json!(digest);
            row["status"] = json!("pending_proposal");
        }
        decode_watch(
            json!({"op": "config.watch", "event": "resync", "stamped": true, "modules": [row]})
                .to_string()
                .as_bytes(),
        )
        .unwrap()
        .unwrap()
    };
    rt.update(|s, _| take_watch(&mut s.data, event(Some("sha256:waiting"))));
    settle(&mut rt, 3);
    assert_eq!(
        calls(&rt)[1..],
        [Call::Status {
            serial: 1,
            rows: Some("sha256:waiting".into())
        }]
    );
}
