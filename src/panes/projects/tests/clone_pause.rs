//! GitHub App clone waits in the existing New project form, using the
//! recorded folder-job reply and the window's controllable clock.

use super::computers::{FLEET, SHED, SHED_BOX, pairing, place};
use super::folder_jobs::{GARDEN_URL, Plan, deliver, here, last_add, shows, wait};
use super::folders::{
    ADD, EMPTY, GITHUB, PUBLIC, adds, close_form, enabled, every, form_with, joined, pass, sent,
    shed_lists, shed_sharing, vault_reads,
};
use super::keys::{focused, tab_to};
use super::no_folder::start_with;
use super::*;
use crate::panes::projects::folders::{ADDRESS, NAME};
use crate::shown::Shown;
use crate::source::project_folders::{Event, VaultAnswer, recorded::Sent};
use alfonso_core::panes::projects::folders::{
    NewSource,
    jobs::{Attempt, JobRef},
    vault::Call,
};
use alfonso_core::wire::projects::{
    folder_jobs::{AddRefusal, Answer, JobStatus, Lost, Started, job_status},
    github::{AccountType, Installation, Page, Read, Repository},
};

const RECORDING: &str =
    include_str!("../../../../fixtures/project-folder-v1.4/vault-rate-limited.json");
const JOB: &str = "folder-fixture-00";
const ACCOUNT: u64 = 4;
const MINUTE: &str = "Try again in 1 minute.";

fn limited() -> JobStatus {
    let rows: Vec<Value> = serde_json::from_str(RECORDING).unwrap();
    job_status(&serde_json::to_vec(&rows[1]["reply"]).unwrap(), JOB).unwrap()
}

fn plan() -> Plan {
    let mut plan = Plan::new();
    plan.adds
        .lock()
        .unwrap()
        .push(Some(Answer::Reply(Started { job_id: JOB.into() })));
    plan.vault = Some(Arc::new(vault));
    plan
}

fn vault(call: &Sent) -> Option<Event> {
    let Sent::Vault(out) = call else { return None };
    Some(Event::Vault {
        ticket: out.ticket,
        answer: match &out.call {
            Call::Accounts => VaultAnswer::Accounts(Read::Listed(
                [(ACCOUNT, "studio-labs"), (9, "oak-studio")]
                    .into_iter()
                    .map(|(installation_id, login)| Installation {
                        installation_id,
                        account_login: login.into(),
                        account_type: AccountType::Organization,
                        contents_read: true,
                    })
                    .collect(),
            )),
            Call::Repositories { .. } => VaultAnswer::Repositories(Read::Listed(Page {
                repositories: ["Example/checkout", "Example/notes"]
                    .into_iter()
                    .map(|name| Repository {
                        full_name: name.into(),
                        default_branch: "main".into(),
                        private: true,
                    })
                    .collect(),
                cursor: None,
            })),
        },
    })
}

fn pick(rt: &mut Runtime<App>, action: Action, at: usize) {
    let id = action.id();
    wait(rt, &id, |rt| enabled(rt, &id) == Some(true));
    tab_to(rt, &id);
    key(rt, Key::Enter);
    let row = format!("menu-item-{at}");
    wait(rt, &row, |rt| rect_of(rt, &row).is_some());
    press(rt, &row);
    wait(rt, "the choice menu closes", |rt| {
        rect_of(rt, &row).is_none()
    });
}

fn choose(rt: &mut Runtime<App>, account: usize, repo: usize) {
    pick(rt, Action::AccountMenu, account);
    pick(rt, Action::RepositoryMenu, repo);
}

fn add_by_key(rt: &mut Runtime<App>) {
    pass(rt, 0.6);
    tab_to(rt, ADD);
    key(rt, Key::Enter);
}

fn add_attempts() -> usize {
    crate::gate::take_attempted()
        .iter()
        .filter(|op| op.kind == "project.folder_add")
        .count()
}

fn authorized_adds() -> usize {
    crate::gate::take_authorized()
        .iter()
        .filter(|op| op.kind == "project.folder_add")
        .count()
}

fn clear_gate_counts() {
    add_attempts();
    authorized_adds();
}

#[test]
fn project_clone_pause_minimum_form_reenables_only_after_the_deadline() {
    let mut rt = window(
        alfonso_core::placement::MIN_SIZE,
        &Calls::default(),
        |_, _| None,
    );
    let plan = plan();
    plan.status(Some(Answer::Reply(limited())));
    plan.play(&mut rt);
    form_with(&mut rt, GITHUB);
    choose(&mut rt, 0, 0);
    assert_eq!(enabled(&rt, ADD), Some(true));
    clear_gate_counts();
    add_by_key(&mut rt);
    wait(&mut rt, MINUTE, |rt| shows(rt, MINUTE));
    assert_eq!(
        enabled(&rt, ADD),
        Some(false),
        "a rate-limited clone disables Add"
    );
    assert_eq!(adds(&rt).len(), 1);
    assert_eq!((add_attempts(), authorized_adds()), (1, 1));

    // Both the notice and Cancel are reachable without making the window bigger.
    tab_to(&mut rt, &Action::CancelForm.id());
    let height = alfonso_core::placement::MIN_SIZE.1;
    wait(
        &mut rt,
        "the clone wait notice and foot are in view",
        |rt| {
            top_of(rt, MINUTE).is_some_and(|y| y >= 0. && y < height)
                && rect_of(rt, ADD).is_some_and(|[_, y, _, h]| y + h <= height)
        },
    );
    key(&mut rt, Key::Tab);
    assert_ne!(
        focused(&rt).as_deref(),
        Some(ADD),
        "Tab skips the paused Add"
    );
    let calls = sent(&rt).len();
    rt.frame(20.);
    assert!(shows(&rt, MINUTE), "there is no countdown");
    assert_eq!(enabled(&rt, ADD), Some(false));
    rt.frame(41.);
    wait(&mut rt, "Add is available again", |rt| {
        enabled(rt, ADD) == Some(true)
    });
    assert!(!shows(&rt, MINUTE));
    assert_eq!(sent(&rt).len(), calls, "expiry sends no reads or clones");
    assert_eq!((add_attempts(), authorized_adds()), (0, 0));

    plan.status(None);
    add_by_key(&mut rt);
    wait(&mut rt, "a fresh key press sends one Add", |rt| {
        adds(rt).len() == 2
    });
    assert_eq!((add_attempts(), authorized_adds()), (1, 1));
    assert_eq!(
        vault_reads(&rt),
        4,
        "each accepted press rechecks the account once"
    );
}

#[test]
fn project_clone_pause_without_a_retry_time_offers_a_new_press() {
    let mut rt = window((1400., 1000.), &Calls::default(), |_, _| None);
    let plan = plan();
    let rows: Vec<Value> = serde_json::from_str(RECORDING).unwrap();
    let mut reply = rows[1]["reply"].clone();
    reply["result"]
        .as_object_mut()
        .unwrap()
        .remove("retry_after_ms");
    let status = job_status(&serde_json::to_vec(&reply).unwrap(), JOB).unwrap();
    plan.status(Some(Answer::Reply(status)));
    plan.play(&mut rt);
    form_with(&mut rt, GITHUB);
    choose(&mut rt, 0, 0);
    add_by_key(&mut rt);
    wait(&mut rt, "Try again later.", |rt| {
        shows(rt, "Try again later.")
    });
    assert_eq!(enabled(&rt, ADD), Some(true));
    assert_eq!(adds(&rt).len(), 1);
    plan.status(None);
    clear_gate_counts();
    add_by_key(&mut rt);
    wait(&mut rt, "a fresh press can try again", |rt| {
        adds(rt).len() == 2
    });
    assert_eq!((add_attempts(), authorized_adds()), (1, 1));
}

fn status_read(rt: &Runtime<App>) -> Option<JobRef> {
    sent(rt).into_iter().find_map(|call| match call {
        Sent::Status(job) if job.job_id == JOB => Some(job),
        _ => None,
    })
}

#[test]
fn project_clone_pause_follows_the_installation_to_another_window_and_computer() {
    let shed = shed_sharing(&every());
    shed_lists(&shed, "/srv/paired/studio");
    let mut w = place(
        (1400., 1000.),
        FLEET,
        &[pairing(SHED, SHED_BOX, "Shed", &shed)],
        joined,
    );
    let rt = &mut w.rt;
    let plan = plan();
    plan.status(None);
    plan.play(rt);
    form_with(rt, GITHUB);
    choose(rt, 0, 0);
    clear_gate_counts();
    add_by_key(rt);
    wait(rt, "the first clone's status was requested", |rt| {
        status_read(rt).is_some()
    });
    assert_eq!((add_attempts(), authorized_adds()), (1, 1));
    assert_eq!(last_add(rt).0, here());
    let job = status_read(rt).unwrap();
    close_form(rt);
    rt.update(|s, _| s.show_view_keyed("Computers"));
    wait(rt, "the first window left Projects", |rt| {
        visible(&rt.state, rt.state.windows.first_id()).is_none()
    });
    deliver(
        rt,
        Event::Status {
            job,
            answer: Answer::Reply(limited()),
        },
    );

    crate::windows::let_tests_open_windows();
    rt.key(KeyEvent {
        key: Key::Command('n'),
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    wait(rt, "the second window", |rt| {
        !rt.shared_window_keys().is_empty()
    });
    let second = rt.shared_window_keys()[0].to_owned();
    rt.with_window(&second, |other| {
        other.update(|s, tx| s.open_view_keyed(rules::TITLE, tx));
        wait(other, "Projects in the second window", |rt| {
            rect_of(rt, "projects-workspace:wk-studio").is_some()
        });
        other.update(|s, tx| {
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s))
        });
        form_with(other, GITHUB);
        wait(other, "the paired computer is offered", |rt| {
            super::super::paired::choice_words(&rt.state)
                .iter()
                .any(|(label, offered)| label == "Shed" && *offered)
        });
        other.update(|s, tx| super::super::paired::pick_for_test(s, Some(SHED_BOX), tx));
        choose(other, 0, 1);
        wait(other, "the other repository's paired folder", |rt| {
            shows(rt, "/srv/paired/studio/notes")
        });
        assert!(shows(other, MINUTE));
        assert_eq!(enabled(other, ADD), Some(false));
        let calls = sent(other).len();
        press(other, ADD);
        assert_eq!(sent(other).len(), calls);
        assert_eq!((add_attempts(), authorized_adds()), (0, 0));

        // Answer each allowed Add with a refusal so the form stays available.
        plan.adds
            .lock()
            .unwrap()
            .extend((0..3).map(|_| Some(Answer::Refused(AddRefusal::GitMissing))));
        choose(other, 1, 0);
        assert!(!shows(other, MINUTE));
        add_by_key(other);
        wait(other, "the other installation sent its Add", |rt| {
            adds(rt).len() == 2
        });
        assert_eq!(adds(other)[1].1["source"]["installation_id"], 9);
        assert_eq!(last_add(other).0.machine, SHED_BOX);
        for (index, start, field, value, kind) in [
            (2, PUBLIC, ADDRESS, GARDEN_URL, "url"),
            (3, EMPTY, NAME, "local-notes", "empty"),
        ] {
            wait(other, "the refused Add returned to the form", |rt| {
                enabled(rt, ADD) == Some(true)
            });
            start_with(other, start);
            wait(other, field, |rt| rect_of(rt, field).is_some());
            type_name(other, field, value);
            assert!(!shows(other, MINUTE));
            add_by_key(other);
            wait(other, "the non-App Add went", |rt| {
                adds(rt).len() == index + 1
            });
            assert_eq!(adds(other)[index].1["source"]["kind"], kind);
        }
        assert_eq!((add_attempts(), authorized_adds()), (3, 3));
        close_form(other);
    })
    .expect("the second window is open");

    rt.update(|s, _| s.show_view_keyed(rules::TITLE));
    wait(rt, "the first window returned to Projects", |rt| {
        rect_of(rt, "projects-workspace:wk-studio").is_some()
    });
    form_with(rt, GITHUB);
    choose(rt, 0, 0);
    assert!(shows(rt, MINUTE));
    assert_eq!(enabled(rt, ADD), Some(false));
    assert_eq!(adds(rt).len(), 4);
    assert_eq!((add_attempts(), authorized_adds()), (0, 0));
}

/// A clone already on its way from a different form when this one opens.
/// The test only supplies its recorded receipt, not another input or write.
fn prior_clone(rt: &mut Runtime<App>) -> JobRef {
    rt.update(|s, _| {
        let owner = &mut Shown::quiet(&mut s.panes.projects).folders.owner;
        owner
            .dispatch(
                Attempt::new(
                    "local",
                    here(),
                    "wk-other",
                    "checkout",
                    NewSource::Github {
                        installation_id: ACCOUNT,
                        repository: "Example/checkout".into(),
                    },
                    "earlier-press",
                )
                .unwrap(),
            )
            .unwrap();
        owner.answered(
            &here(),
            "earlier-press",
            Answer::Reply(Started { job_id: JOB.into() }),
        );
        s.wake_for_poll();
    });
    wait(rt, "a status read for the earlier clone", |rt| {
        status_read(rt).is_some()
    });
    status_read(rt).unwrap()
}

#[test]
fn project_clone_pause_rejects_stale_pointer_and_key_before_the_gate() {
    for keyboard in [false, true] {
        let mut rt = window((1400., 1000.), &Calls::default(), |_, _| None);
        let plan = plan();
        plan.status(None);
        plan.play(&mut rt);
        let job = prior_clone(&mut rt);
        form_with(&mut rt, GITHUB);
        choose(&mut rt, 0, 1);
        pass(&mut rt, 0.6);
        assert_eq!(enabled(&rt, ADD), Some(true));
        let [x, y, w, h] = rect_of(&rt, ADD).unwrap();
        let (x, y) = (x + w / 2., y + h / 2.);
        if keyboard {
            tab_to(&mut rt, ADD);
        } else {
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.frame(0.);
        }
        clear_gate_counts();
        let calls = sent(&rt).len();
        rt.update(move |s, _| {
            // The input still belongs to the enabled control last drawn.
            let now = crate::gate::now(s);
            Shown::quiet(&mut s.panes.projects).folders.owner.job_read(
                &job,
                Answer::Reply(limited()),
                now,
            );
        });
        if keyboard {
            key(&mut rt, Key::Enter);
        } else {
            rt.pointer_up(x, y);
            rt.frame(0.);
        }
        wait(&mut rt, MINUTE, |rt| shows(rt, MINUTE));
        assert_eq!(
            add_attempts(),
            0,
            "stale input must not reach the gate (keyboard={keyboard})"
        );
        assert_eq!(authorized_adds(), 0);
        assert_eq!(
            sent(&rt).len(),
            calls,
            "stale input must not even recheck the account"
        );
    }
}

#[test]
fn project_clone_pause_rejects_a_start_after_its_account_recheck() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let mut rt = window((1400., 1000.), &Calls::default(), |_, _| None);
    let mut plan = plan();
    plan.status(None);
    let vault_count = AtomicUsize::new(0);
    plan.vault = Some(Arc::new(move |call| {
        (vault_count.fetch_add(1, Ordering::SeqCst) != 2)
            .then(|| vault(call))
            .flatten()
    }));
    plan.play(&mut rt);
    let job = prior_clone(&mut rt);
    form_with(&mut rt, GITHUB);
    choose(&mut rt, 0, 1);
    clear_gate_counts();
    add_by_key(&mut rt);
    wait(
        &mut rt,
        "three vault calls, including the last recheck",
        |rt| vault_reads(rt) == 3,
    );
    assert_eq!((add_attempts(), authorized_adds()), (1, 1));
    let calls = sent(&rt);
    let rechecked = vault(calls.last().unwrap()).expect("the final read still lists the account");
    rt.update(move |s, _| {
        // The failure is learned in the same poll that accepts the recheck,
        // before the form can redraw and invalidate the original press.
        Shown::quiet(&mut s.data.project_folders).events.extend([
            Event::Status {
                job,
                answer: Answer::Reply(limited()),
            },
            rechecked,
        ]);
        s.wake_for_poll();
    });
    wait(&mut rt, MINUTE, |rt| shows(rt, MINUTE));
    assert!(
        adds(&rt).is_empty(),
        "the final recheck must not start a paused clone"
    );
    assert_eq!(sent(&rt).len(), calls.len());
    assert_eq!((add_attempts(), authorized_adds()), (0, 0));
}

#[test]
fn project_clone_pause_holds_an_unanswered_add_then_recovers_with_the_same_key_and_bytes() {
    let mut rt = window((1400., 1000.), &Calls::default(), |_, _| None);
    let plan = plan();
    *plan.adds.lock().unwrap() = vec![Some(Answer::Lost(Lost::Unknown)), None];
    plan.status(None);
    plan.play(&mut rt);
    let prior = prior_clone(&mut rt);
    form_with(&mut rt, GITHUB);
    choose(&mut rt, 0, 1);
    clear_gate_counts();
    add_by_key(&mut rt);
    let retry = Action::FolderTryAgain(0).id();
    wait(&mut rt, "the unanswered Add offers Try again", |rt| {
        enabled(rt, &retry) == Some(true)
    });
    assert_eq!((add_attempts(), authorized_adds()), (1, 1));

    let rows: Vec<Value> = serde_json::from_str(RECORDING).unwrap();
    let mut reply = rows[1]["reply"].clone();
    reply["result"]["retry_after_ms"] = json!(6_001);
    let status = job_status(&serde_json::to_vec(&reply).unwrap(), JOB).unwrap();
    tab_to(&mut rt, &retry);
    let calls = sent(&rt).len();
    rt.update(move |s, _| {
        let now = crate::gate::now(s);
        Shown::quiet(&mut s.panes.projects).folders.owner.job_read(
            &prior,
            Answer::Reply(status),
            now,
        );
    });
    key(&mut rt, Key::Enter);
    wait(&mut rt, "Try again in 7 seconds.", |rt| {
        shows(rt, "Try again in 7 seconds.")
    });
    assert_eq!(enabled(&rt, &retry), Some(false));
    press(&mut rt, &retry);
    assert_eq!((add_attempts(), authorized_adds()), (0, 0));
    assert_eq!(sent(&rt).len(), calls);

    rt.frame(7.);
    wait(&mut rt, "Try again is available", |rt| {
        enabled(rt, &retry) == Some(true)
    });
    assert_eq!(
        sent(&rt).len(),
        calls,
        "expiry does not send the unanswered request"
    );
    assert_eq!((add_attempts(), authorized_adds()), (0, 0));
    tab_to(&mut rt, &retry);
    key(&mut rt, Key::Enter);
    wait(&mut rt, "a fresh press sends a single retry", |rt| {
        adds(rt).len() == 2
    });
    assert_eq!((add_attempts(), authorized_adds()), (1, 1));
    let requests: Vec<_> = sent(&rt)
        .into_iter()
        .filter_map(|call| match call {
            Sent::Add {
                computer,
                key,
                request,
            } => Some((computer, key, request.request().body())),
            _ => None,
        })
        .collect();
    assert_eq!(requests.len(), 2);
    assert_eq!(
        requests[0], requests[1],
        "Try again uses the same destination, key and body"
    );
    assert_eq!(
        sent(&rt).len(),
        calls + 1,
        "recovery sends only the same Add"
    );
}
