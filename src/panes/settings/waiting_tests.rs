//! Press the controls on their real pages while their stand-ins hold the answers.

use super::*;
use crate::source::permission_setup as service;
use crate::test_support::waiting::{Observation, observe};
use alfonso_core::panes::settings::computer_permissions::Feature;
use alfonso_core::wire::permission_setup::RequestAnswer;

fn permission_check() -> Observation {
    let mut rt = service::tests::window((1280., 800.));
    service::tests::on_page(&mut rt);
    let key = computer_permissions::check_key(pane_id(&rt.state));
    rt.update(|_, tx| crate::ui::focus(tx, key.clone()));
    settle(&mut rt, 2);
    observe(
        &mut rt,
        &key,
        |rt| {
            rt.state
                .data
                .permission_setup_reads
                .calls
                .as_ref()
                .unwrap()
                .iter()
                .any(|call| matches!(call, service::Call::Check(_)))
        },
        |rt| {
            let (call, serial) = service::tests::only(rt);
            assert_eq!(call, service::Call::Check(serial));
            rt.update(|s, _| {
                s.data.permission_setup_answered(service::Answer::Read(
                    serial,
                    Ok(service::tests::checked()),
                ));
            });
        },
        |rt| {
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(&key) && !e.disabled)
        },
    )
}

fn turn_on_calendars() -> Observation {
    let mut rt = service::tests::window((1280., 800.));
    service::tests::on_page(&mut rt);
    rt.update(|s, _| {
        s.data.permission_setup.show_requests();
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(crate::gate::now(s));
    });
    let row = computer_permissions::row_key(pane_id(&rt.state), Feature::Calendar);
    let key = format!("{row}-calendars-open");
    rt.update(|_, tx| crate::ui::focus(tx, key.clone()));
    settle(&mut rt, 3);
    observe(
        &mut rt,
        &key,
        |rt| {
            rt.state
                .data
                .permission_setup_reads
                .calls
                .as_ref()
                .unwrap()
                .iter()
                .any(|call| matches!(call, service::Call::Request(..)))
        },
        |rt| {
            let (call, serial) = service::tests::only(rt);
            let service::Call::Request(_, row) = call else {
                panic!("expected a permission request")
            };
            let state = serde_json::from_value(serde_json::json!({
                "feature": row.feature,
                "permission": row.permission,
                "state": "granted",
                "relaunch_required": false,
            }))
            .unwrap();
            rt.update(|s, _| {
                s.data.permission_setup_answered(service::Answer::Requested(
                    serial,
                    RequestAnswer::State(state),
                ))
            });
        },
        |rt| !rt.state.data.permission_setup.press_waits(),
    )
}

#[test]
fn waiting_controls_keep_their_places() {
    type Case = (&'static str, fn() -> Observation);
    let cases: [Case; 6] = [
        (
            "Browser and Computer Use / Check again",
            browser_line::observe_check_again,
        ),
        ("Computer permissions / Check again", permission_check),
        (
            "Computer permissions / Turn on Calendars",
            turn_on_calendars,
        ),
        (
            "Routing / Try again (task list)",
            check_page::observe_routing_list_retry,
        ),
        ("Routing / Try again (model check)", || {
            check_page::observe_routing_model_check(true)
        }),
        ("Routing / Check again (report)", || {
            check_page::observe_routing_model_check(false)
        }),
    ];
    let observed = cases.map(|(name, measure)| (name, measure(), &[][..], true));
    let [review, apply] = edits::observe_module_settings();
    // Review intentionally opens a separate dialog. Apply leaves the form
    // behind it read-only until the answer, without moving the dialog's foot.
    let dialog = [
        (
            "Module settings / Review",
            review,
            &[super::review::REVIEW, super::review::DISCARD][..],
            false,
        ),
        (
            "Module settings / Apply",
            apply,
            &[
                crate::dialog::settings_review::APPLY,
                crate::dialog::settings_review::BACK,
            ][..],
            true,
        ),
    ];
    for (name, seen, keys, keeps_focus) in observed.into_iter().chain(dialog) {
        let moved = seen.while_waiting_at(keys);
        assert!(moved.is_empty(), "{name}: {moved:#?}");
        if keeps_focus {
            assert_eq!(
                seen.focus_problem(),
                None,
                "{name} lost focus or didn't dim"
            );
        }
    }
}
