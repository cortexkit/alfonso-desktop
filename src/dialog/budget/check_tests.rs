//! Check an Alfonso, driven through the app with its reads recorded and
//! answered by the test from the published reply
//! (`fixtures/budget-media-v1.5/media-check.reply.json`): one read for each
//! complete choice and each Check again, only the latest request's answer
//! taken, and a check that is no longer current let go without a read of
//! its own.

use subc_client_rs::ConnectionState;

use super::*;
use crate::panes::analytics::budget_media::check_key;
use crate::panes::analytics::budget_media::tests::{
    Bench, Status, bench, install, published, set_status, wrapped,
};
use crate::source::spending_reads::media_check::{self as reads};

/// 2 January 2026, 08:01 UTC: before every reset the published check shows.
const NOW: i64 = 1_767_340_900_000;

fn calls(bench: &Bench) -> Vec<Call> {
    bench.state().data.media_check.calls.clone().unwrap()
}

fn state(bench: &Bench) -> Option<&State> {
    top(bench.state(), bench.a()).map(|form| &form.state)
}

fn dialog_of(bench: &Bench) -> u64 {
    top(bench.state(), bench.a())
        .expect("Check a Fonso is open")
        .dialog
}

/// The sample fleet's Alfonsos, which this computer lists.
fn alfonsos(bench: &Bench) -> Vec<String> {
    crate::panes::settings::with_spending_inputs(bench.state(), |inputs| {
        inputs.agents.iter().map(|named| named.id.clone()).collect()
    })
}

fn pick_agent(bench: &mut Bench, agent: &str) {
    let dialog = dialog_of(bench);
    let agent = agent.to_owned();
    bench.in_a(move |s, tx| {
        choose(s, dialog, tx, |form| {
            let changed = form.agent.as_deref() != Some(&agent);
            form.agent = Some(agent);
            changed
        })
    });
    bench.all();
}

/// Answers `call` with the published reply.
fn answer(bench: &mut Bench, call: &Call) {
    let call = call.clone();
    bench.rt.update(move |s, _| {
        let reply = wrapped(include_bytes!(
            "../../../fixtures/budget-media-v1.5/media-check.reply.json"
        ));
        reads::answer(&mut s.data, &call, Ok(&reply));
    });
    bench.all();
}

/// Budgets over the published rules, with Check an Alfonso open.
fn opened() -> Bench {
    let mut bench = bench(Some(published()), Status::Rules, false);
    bench.rt.update(|s, _| s.model.now = NOW);
    let pane = bench.pane(bench.a());
    bench.click(&check_key(pane));
    assert_eq!(state(&bench), Some(&State::Choose));
    bench
}

/// The dialog showing the check for the first Alfonso.
fn checked() -> Bench {
    let mut bench = opened();
    let agent = alfonsos(&bench)[0].clone();
    pick_agent(&mut bench, &agent);
    let call = calls(&bench)[0].clone();
    answer(&mut bench, &call);
    assert!(matches!(state(&bench), Some(State::Shown { .. })));
    bench
}

#[test]
fn a_departed_alfonso_cannot_keep_a_result_or_accept_a_late_answer() {
    for answered in [false, true] {
        let mut bench = opened();
        let listed = bench.state().model.agents.clone();
        let agent = alfonsos(&bench)[0].clone();
        pick_agent(&mut bench, &agent);
        let pending = calls(&bench)[0].clone();
        if answered {
            answer(&mut bench, &pending);
            assert!(matches!(state(&bench), Some(State::Shown { .. })));
        }
        let removed = agent.clone();
        bench.in_a(move |s, _| s.model.agents.retain(|a| a.id != removed));
        bench.all();
        assert!(!alfonsos(&bench).contains(&agent));
        if !answered {
            answer(&mut bench, &pending);
        }
        assert!(
            matches!(state(&bench), Some(State::Unlisted(_))),
            "answered before leaving: {answered}, state: {:?}",
            state(&bench)
        );
        bench.in_a(move |s, _| s.model.agents = listed);
        bench.all();
        assert_eq!(state(&bench), Some(&State::Stale));
        assert_eq!(calls(&bench).len(), 1);
        bench.click(AGAIN);
        assert_eq!(calls(&bench).len(), 2);
        assert_eq!(calls(&bench)[1].asked.agent_id(), agent);
    }
}

#[test]
fn a_choice_that_is_listed_again_can_be_checked_without_reopening() {
    let mut bench = opened();
    let listed = bench.state().model.agents.clone();
    let agent = alfonsos(&bench)[0].clone();
    let removed = agent.clone();
    bench.in_a(move |s, _| s.model.agents.retain(|a| a.id != removed));
    pick_agent(&mut bench, &agent);
    assert!(matches!(state(&bench), Some(State::Unlisted(_))));
    bench.in_a(move |s, _| s.model.agents = listed);
    bench.all();
    assert!(alfonsos(&bench).contains(&agent));
    assert!(calls(&bench).is_empty());
    assert_eq!(state(&bench), Some(&State::Stale));
    bench.click(AGAIN);
    let sent = calls(&bench);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].asked.agent_id(), agent);
}

#[test]
fn a_choice_from_the_old_menu_cannot_check_a_departed_alfonso() {
    let mut bench = opened();
    let agents = alfonsos(&bench);
    let old = agents[0].clone();
    let removed = old.clone();
    bench.in_a(move |s, _| s.model.agents.retain(|a| a.id != removed));
    assert!(!alfonsos(&bench).contains(&old));
    pick_agent(&mut bench, &old);
    assert!(calls(&bench).is_empty(), "the former Fonso was checked");
    pick_agent(&mut bench, &agents[1]);
    let sent = calls(&bench);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].asked.agent_id(), agents[1]);
}

#[test]
fn a_project_no_longer_in_the_picker_cannot_be_checked_or_silently_removed() {
    let mut bench = opened();
    let id = dialog_of(&bench);
    let agent = alfonsos(&bench)[0].clone();
    let absent = "former-project";
    assert!(
        !budget_media::people(bench.state())
            .roster()
            .projects
            .iter()
            .any(|p| p.id == absent)
    );
    bench.in_a(move |s, tx| {
        choose(s, id, tx, |form| {
            form.project = Some(absent.into());
            true
        })
    });
    pick_agent(&mut bench, &agent);
    assert!(
        calls(&bench).is_empty(),
        "the absent project must not result in a check"
    );
    bench.in_a(move |s, tx| {
        choose(s, id, tx, |form| {
            form.project = None;
            true
        })
    });
    bench.all();
    let sent = calls(&bench);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].asked.project_id().is_none());
}

#[test]
fn a_failure_and_reconnect_in_the_same_poll_still_leave_check_again() {
    let mut bench = opened();
    let agent = alfonsos(&bench)[0].clone();
    pick_agent(&mut bench, &agent);
    let pending = calls(&bench)[0].clone();
    bench.rt.update(move |s, _| {
        crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped);
        reads::answer(&mut s.data, &pending, Err(Unread::NotRunning));
    });
    bench.all();
    assert_eq!(
        state(&bench),
        Some(&State::Stale),
        "error belongs to the old connection"
    );
    assert_eq!(calls(&bench).len(), 1);
}

#[test]
fn a_check_covered_during_its_answer_does_not_wait_forever() {
    let mut bench = opened();
    let agent = alfonsos(&bench)[0].clone();
    pick_agent(&mut bench, &agent);
    let pending = calls(&bench)[0].clone();
    let a = bench.a();
    let id = dialog_of(&bench);
    // A rule's facts stay open while the section shows the rule's balance,
    // so the cover lasts through the polls that take the answer.
    let pane = bench.pane(a);
    bench.in_a(move |s, _| {
        s.cover_with_reader(
            a,
            Dialog::Budget(Box::new(Opened::Facts {
                rule: "project-media".into(),
                pane,
            })),
            None,
        )
    });
    assert!(state(&bench).is_none());
    answer(&mut bench, &pending);
    // Still covered, by the same facts, over the same Check dialog.
    assert!(matches!(
        &*bench.state().windows.get(a).dialog,
        Some(Dialog::Budget(opened)) if matches!(&**opened, Opened::Facts { .. })
    ));
    assert_eq!(dialogs(bench.state(), a), [id]);
    bench.in_a(|s, _| s.close_dialog(s.windows.first_id()));
    bench.all();
    assert_eq!(
        dialog_of(&bench),
        id,
        "the same Check dialog is on top again"
    );
    assert!(
        matches!(state(&bench), Some(State::Shown { .. } | State::Stale)),
        "{:?}",
        state(&bench)
    );
    assert_eq!(calls(&bench).len(), 1);
}

#[test]
fn each_choice_reads_once_and_only_the_latest_request_is_taken() {
    let mut bench = opened();
    let fleet = alfonsos(&bench);
    let (first, second) = (fleet[0].clone(), fleet[1].clone());
    // A project alone asks for nothing: a check needs an Alfonso.
    let dialog = dialog_of(&bench);
    bench.in_a(move |s, tx| {
        choose(s, dialog, tx, |form| {
            form.project = Some("example-project".into());
            true
        })
    });
    bench.all();
    assert!(calls(&bench).is_empty());
    assert_eq!(state(&bench), Some(&State::Choose));
    bench.in_a(move |s, tx| {
        choose(s, dialog, tx, |form| {
            form.project = None;
            true
        })
    });
    // A, then B, then A again: three reads, each once.
    pick_agent(&mut bench, &first);
    pick_agent(&mut bench, &first);
    pick_agent(&mut bench, &second);
    pick_agent(&mut bench, &first);
    let sent = calls(&bench);
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert_eq!(sent[0].asked.agent_id(), first);
    assert_eq!(sent[0].asked.project_id(), None);
    assert_eq!(sent[1].asked.agent_id(), second);
    assert_eq!(sent[0].asked, sent[2].asked);
    // The first two answers come late, the first even for the same choice:
    // neither is taken.
    answer(&mut bench, &sent[0]);
    answer(&mut bench, &sent[1]);
    assert!(
        matches!(state(&bench), Some(State::Waiting { request, .. }) if *request == sent[2].request)
    );
    answer(&mut bench, &sent[2]);
    assert!(matches!(state(&bench), Some(State::Shown { .. })));
    assert_eq!(calls(&bench).len(), 3);
}

#[test]
fn a_closed_dialog_takes_no_answer_and_a_new_one_starts_over() {
    let mut bench = opened();
    let agent = alfonsos(&bench)[0].clone();
    pick_agent(&mut bench, &agent);
    bench.click(DONE);
    assert!(top(bench.state(), bench.a()).is_none());
    let call = calls(&bench)[0].clone();
    answer(&mut bench, &call);
    let pane = bench.pane(bench.a());
    bench.click(&check_key(pane));
    assert_eq!(state(&bench), Some(&State::Choose));
    assert_eq!(calls(&bench).len(), 1);
}

/// Something that happens to the app, by name.
type Trigger = (&'static str, fn(&mut App));

#[test]
fn each_trigger_lets_the_check_go_without_reading_again() {
    let triggers: [Trigger; 5] = [
        ("a newer status revision", |s| {
            let revision = match s.data.spending.read.as_ref() {
                Some(Ok(read)) => read.status.revision,
                _ => 0,
            };
            set_status(s, Status::Rules, Some(revision + 1));
        }),
        ("a reset the check shows", |s| {
            let reset = match top(s, s.windows.first_id()).map(|form| &form.state) {
                Some(State::Shown { check, .. }) => first_reset(check),
                _ => None,
            };
            s.model.now = reset.expect("the published check shows a reset");
        }),
        ("a new settings generation", |s| {
            install(s, Some(&published()), 2)
        }),
        ("a save of Budgets' draft", |s| reads::applied(&mut s.data)),
        ("a changed connection", |s| {
            crate::source::connection::connection_changed(&mut s.data, ConnectionState::Dropped)
        }),
    ];
    for (trigger, act) in triggers {
        let mut bench = checked();
        bench.rt.update(move |s, _| act(s));
        bench.all();
        assert_eq!(state(&bench), Some(&State::Stale), "{trigger}");
        assert_eq!(calls(&bench).len(), 1, "{trigger}: no read of its own");
        // Check again reads the same choice once.
        bench.click(AGAIN);
        assert_eq!(calls(&bench).len(), 2, "{trigger}");
        assert!(
            matches!(state(&bench), Some(State::Waiting { .. })),
            "{trigger}"
        );
    }
}

#[test]
fn an_equivalent_refresh_keeps_the_check() {
    let mut bench = checked();
    bench.rt.update(|s, _| set_status(s, Status::Rules, None));
    bench.all();
    assert!(matches!(state(&bench), Some(State::Shown { .. })));
    assert_eq!(calls(&bench).len(), 1);
}

#[test]
fn a_pending_check_goes_with_its_trigger_and_its_answer_is_dropped() {
    let mut bench = opened();
    let agent = alfonsos(&bench)[0].clone();
    pick_agent(&mut bench, &agent);
    bench.rt.update(|s, _| reads::applied(&mut s.data));
    bench.all();
    assert_eq!(state(&bench), Some(&State::Stale));
    let call = calls(&bench)[0].clone();
    answer(&mut bench, &call);
    assert_eq!(state(&bench), Some(&State::Stale));
}

#[test]
fn check_again_after_support_went_sends_nothing() {
    let mut bench = checked();
    bench.rt.update(|s, _| reads::applied(&mut s.data));
    bench.all();
    bench.rt.update(|s, _| set_status(s, Status::Absent, None));
    bench.all();
    bench.click(AGAIN);
    assert!(
        matches!(state(&bench), Some(State::Failed(why)) if why == alfonso_core::panes::spending::media::list::CHECK_NOT_OFFERED),
        "{:?}",
        state(&bench)
    );
    assert_eq!(calls(&bench).len(), 1);
}

/// Covers the Check an Alfonso dialog in window A with a rule's facts,
/// which stay open while the section shows that rule's balance.
fn cover(bench: &mut Bench) {
    let a = bench.a();
    let pane = bench.pane(a);
    bench.in_a(move |s, _| {
        s.cover_with_reader(
            a,
            Dialog::Budget(Box::new(Opened::Facts {
                rule: "project-media".into(),
                pane,
            })),
            None,
        )
    });
}

#[test]
fn a_departed_project_retires_its_read_and_an_answer_after_its_return_is_dropped() {
    use alfonso_core::panes::spending::media::UNKNOWN_PROJECT;
    let mut bench = opened();
    let agent = alfonsos(&bench)[0].clone();
    let project = budget_media::people(bench.state()).roster().projects[0]
        .id
        .clone();
    let id = dialog_of(&bench);
    let chosen = project.clone();
    bench.in_a(move |s, tx| {
        choose(s, id, tx, |form| {
            form.project = Some(chosen);
            true
        })
    });
    pick_agent(&mut bench, &agent);
    let sent = calls(&bench);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].asked.project_id(), Some(project.as_str()));
    let pending = sent[0].clone();
    let registry = bench.state().data.projects.registry.clone();
    let gone = project.clone();
    bench.in_a(move |s, _| {
        Shown::apply(&mut s.data.projects, |held| {
            if let Some(projects) = held
                .registry
                .as_mut()
                .and_then(|listing| listing.projects.as_mut())
            {
                projects.retain(|listed| listed.id() != Some(gone.as_str()));
            }
            true
        });
    });
    bench.all();
    assert_eq!(state(&bench), Some(&State::Unlisted(UNKNOWN_PROJECT)));
    // Both choices stay as the person left them.
    let form = top(bench.state(), bench.a()).unwrap();
    assert_eq!(
        (form.agent.as_deref(), form.project.as_deref()),
        (Some(agent.as_str()), Some(project.as_str()))
    );
    bench.in_a(move |s, _| {
        Shown::apply(&mut s.data.projects, |held| {
            held.registry = registry;
            true
        });
    });
    bench.all();
    assert_eq!(state(&bench), Some(&State::Stale));
    // The retired read's answer lands only after the project came back.
    answer(&mut bench, &pending);
    assert_eq!(state(&bench), Some(&State::Stale));
    assert_eq!(calls(&bench).len(), 1);
}

#[test]
fn a_covered_check_lets_go_of_a_departed_alfonso_too() {
    let mut bench = checked();
    let a = bench.a();
    let id = dialog_of(&bench);
    let agent = top(bench.state(), a).unwrap().agent.clone().unwrap();
    cover(&mut bench);
    bench.in_a(move |s, _| s.model.agents.retain(|listed| listed.id != agent));
    bench.all();
    assert!(state(&bench).is_none(), "the facts still cover it");
    assert!(
        matches!(
            held(bench.state(), a, id).map(|form| &form.state),
            Some(State::Unlisted(_))
        ),
        "{:?}",
        held(bench.state(), a, id).map(|form| &form.state)
    );
    assert_eq!(calls(&bench).len(), 1);
}

#[test]
fn moving_away_retires_the_check_even_if_the_fleet_keeps_the_alfonso() {
    let mut bench = opened();
    let agent = alfonsos(&bench)[0].clone();
    pick_agent(&mut bench, &agent);
    let first = calls(&bench)[0].clone();
    let place = |bench: &mut Bench, status: &str| {
        bench.in_a(|s, _| {
            let row = s
                .model
                .agents
                .iter_mut()
                .find(|row| row.id == agent)
                .unwrap();
            row.place = Some(
                serde_json::from_value(serde_json::json!({
                    "agent_id":agent, "status":status, "stale":false
                }))
                .unwrap(),
            );
        });
        bench.all();
        let listed = alfonsos(bench).contains(&agent);
        assert_eq!(budget_media::alfonso_listed(bench.state(), &agent), listed);
        assert_eq!(listed, status == "held_here");
    };
    place(&mut bench, "held_elsewhere");
    assert!(matches!(state(&bench), Some(State::Unlisted(_))));
    place(&mut bench, "held_here");
    assert_eq!(state(&bench), Some(&State::Stale));
    assert_eq!(calls(&bench).len(), 1);
    bench.click(AGAIN);
    let second = calls(&bench)[1].clone();
    assert_ne!(first.request, second.request);
    answer(&mut bench, &first);
    assert!(
        matches!(state(&bench), Some(State::Waiting { request, .. }) if *request == second.request)
    );
    answer(&mut bench, &second);
    assert!(matches!(state(&bench), Some(State::Shown { .. })));
    place(&mut bench, "archived");
    assert!(matches!(state(&bench), Some(State::Unlisted(_))));
    assert_eq!(calls(&bench).len(), 2);
}

#[test]
fn an_unrelated_addition_to_the_lists_keeps_the_check() {
    let mut bench = checked();
    bench.in_a(|s, _| {
        let mut extra = s.model.agents[0].clone();
        extra.id = "an-unrelated-alfonso".into();
        s.model.agents.push(extra);
    });
    bench.all();
    assert!(matches!(state(&bench), Some(State::Shown { .. })));
    assert_eq!(calls(&bench).len(), 1);
}

/// Check again and Try again stand alone in the dialog's body as outlined
/// commands at the form's height, in the shared face, and Return still
/// presses Check again.
#[test]
fn check_again_and_try_again_wear_the_shared_face_and_press_on_return() {
    use crate::panes::analytics::commands_tests::form_plain_faults;
    use alfonso_core::panes::settings::preview::{CHECK_AGAIN, TRY_AGAIN};

    let mut bench = opened();
    let agent = alfonsos(&bench)[0].clone();
    pick_agent(&mut bench, &agent);
    let pending = calls(&bench)[0].clone();
    bench.rt.update(move |s, _| {
        reads::answer(&mut s.data, &pending, Err(Unread::NotRunning));
    });
    bench.all();
    assert!(matches!(state(&bench), Some(State::Failed(_))));
    let faults = form_plain_faults(&bench.rt, AGAIN, TRY_AGAIN);
    assert!(faults.is_empty(), "{}", faults.join("\n"));

    let mut bench = opened();
    let listed = bench.state().model.agents.clone();
    let agent = alfonsos(&bench)[0].clone();
    let removed = agent.clone();
    bench.in_a(move |s, _| s.model.agents.retain(|a| a.id != removed));
    pick_agent(&mut bench, &agent);
    bench.in_a(move |s, _| s.model.agents = listed);
    bench.all();
    assert_eq!(state(&bench), Some(&State::Stale));
    let faults = form_plain_faults(&bench.rt, AGAIN, CHECK_AGAIN);
    assert!(faults.is_empty(), "{}", faults.join("\n"));
    assert!(calls(&bench).is_empty());
    bench.in_a(|_, tx| tx.focus(AGAIN, true));
    bench.all();
    bench.rt.key(rune::KeyEvent {
        key: rune::Key::Enter,
        mods: rune::Mods::default(),
    });
    bench.all();
    assert_eq!(calls(&bench).len(), 1, "Return pressed Check again");
}
