//! The shared budget screens in a real window at three reference sizes
//! (980 × 640, 1280 × 800 and 1728 × 1080): Budgets under
//! This computer and under All computers, the open editor, the review and
//! each of its outcomes, the delivery results and the local restore.
//!
//! Each screen is reached through the window test harness this module sits
//! in, over its synthetic replies and in-memory approval key, by the same
//! presses a person makes. A `--scene` picture can't show these screens: its
//! window only looks, and a window that only looks never offers the review's
//! actions. The tests here check the confirmed words, that every control is
//! whole, apart and reachable by Tab, and the order of the delivery rows; an
//! ignored test writes each screen's picture and laid-out boxes for
//! comparison with reference pictures, which aren't in the repository.

use std::{
    path::{Path, PathBuf},
    sync::mpsc::Sender,
};

use alfonso_core::{
    panes::settings::review::{PlanAnswer, PlanId},
    wire::{
        setting_status::RecordKey,
        spend_limits::{Computer, Sent, Stamp},
    },
};
use rune::render::write_png;
use serde_json::Value;

use super::{
    races::{invalidated, pause_check, start_check},
    retry::{PUBLISH, STATUS, lose_first, retry_button, wait_call},
    service::Reply,
    *,
};
use crate::{
    dialog::{
        Dialog,
        budget::{APPLY, BACK, Opened},
    },
    screen_tests::{gpu::Pictures, nothing_touches, settle},
    source::settings_reads::take_level_plan,
};

/// The reference window sizes, all at one pixel per point.
const SIZES: [(f32, f32); 3] = [(980., 640.), (1280., 800.), (1728., 1080.)];

/// Other computers in the delivery results.
const OFFICE: &str = "dddddddddddddddddddddddddddddddd";
const PORTABLE: &str = "cccccccccccccccccccccccccccccccc";
const STUDIO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

const CHANGED: &str = "Someone changed the shared budget.";
const DRAFT_KEPT: &str =
    "Your draft is still here. Compare it with the latest limits before applying it.";
const OVERRIDE_HERE: &str = "This computer keeps its own daily limit of $15.00.";
const HUB_DRAFT: &str =
    "Your draft stays here. Nothing will be sent automatically when the hub reconnects.";

/// One screen. The first nine pair with reference pictures, named as
/// those are; the rest are the review's other outcomes, in the same layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shot {
    Here,
    Shared,
    SharedEdit,
    Approve,
    Results,
    Restore,
    Stale,
    Offline,
    Lost,
    /// Done has closed the editor. The comparison can now be reviewed.
    Staged,
    NotSent,
    OperatorRequired,
    InvalidRequest,
    BadSignature,
    /// The fresh read before the review can be approved.
    Checking,
    /// The confirmation on this computer is open.
    Signing,
    /// The change was handed to the hub and no answer came yet.
    Saving,
    /// Try again's check before it sends the same change again.
    RetryChecking,
    /// The hub didn't answer and nothing may be sent again from here.
    Unconfirmed,
    /// The hub refused the change for a conflicting record.
    Conflict,
    /// The approval key was read again during the confirmation.
    Invalidated,
    /// Compare found the shared budget already at the new amount.
    Matches,
    /// The halves of the fresh read disagree, so nothing was verified.
    CheckFailed,
    /// The hub's plan doesn't match the change.
    PlanFailed,
    /// The person declined the confirmation.
    SignerCancelled,
    /// The confirmation couldn't run.
    SignerFailed,
    /// The approval key's registration is gone, so this computer can't
    /// approve the change.
    Ineligible,
    /// The app's words for two recorded delivery answers, kept as they are
    /// until the person decides them.
    Flagged,
}

impl Shot {
    const DRAWN: [Self; 9] = [
        Self::Here,
        Self::Shared,
        Self::SharedEdit,
        Self::Approve,
        Self::Results,
        Self::Restore,
        Self::Stale,
        Self::Offline,
        Self::Lost,
    ];

    const PROGRESS: [Self; 5] = [
        Self::Checking,
        Self::Signing,
        Self::Saving,
        Self::RetryChecking,
        Self::Unconfirmed,
    ];

    const REJECTIONS: [Self; 12] = [
        Self::NotSent,
        Self::OperatorRequired,
        Self::InvalidRequest,
        Self::BadSignature,
        Self::Conflict,
        Self::Invalidated,
        Self::Matches,
        Self::CheckFailed,
        Self::PlanFailed,
        Self::SignerCancelled,
        Self::SignerFailed,
        Self::Ineligible,
    ];

    /// The reference picture's name for the first nine, so a picture
    /// pairs with `<name>-<width>.png` among the reference pictures.
    fn name(self) -> &'static str {
        match self {
            Self::Here => "here",
            Self::Shared => "shared",
            Self::SharedEdit => "shared-edit",
            Self::Approve => "approve",
            Self::Results => "results",
            Self::Restore => "restore",
            Self::Stale => "stale",
            Self::Offline => "offline",
            Self::Lost => "lost",
            Self::NotSent => "outcome-not-sent",
            Self::Staged => "staged",
            Self::OperatorRequired => "outcome-operator-required",
            Self::InvalidRequest => "outcome-invalid-request",
            Self::BadSignature => "outcome-unverified-confirmation",
            Self::Checking => "outcome-checking",
            Self::Signing => "outcome-signing",
            Self::Saving => "outcome-saving",
            Self::RetryChecking => "outcome-retry-checking",
            Self::Unconfirmed => "outcome-unconfirmed",
            Self::Conflict => "outcome-conflict",
            Self::Invalidated => "outcome-invalidated",
            Self::Matches => "outcome-matches",
            Self::CheckFailed => "outcome-check-failed",
            Self::PlanFailed => "outcome-plan-failed",
            Self::SignerCancelled => "outcome-signer-cancelled",
            Self::SignerFailed => "outcome-signer-failed",
            Self::Ineligible => "outcome-ineligible",
            Self::Flagged => "flagged-delivery-words",
        }
    }

    fn is_page(self) -> bool {
        matches!(
            self,
            Self::Here | Self::Shared | Self::SharedEdit | Self::Staged
        )
    }

    /// The words the screen must show exactly, each as one drawn text.
    fn words(self) -> Vec<&'static str> {
        let comparison = [
            "Review 1 change",
            "All computers · All paid usage",
            "Daily limit",
            "Current",
            "$12.00",
            "New",
            "$20.00",
        ];
        let stale = |why| vec!["Review again", why, DRAFT_KEPT];
        let offline = |why| vec!["Can’t save the shared budget", why];
        match self {
            Self::Here => vec![
                "Limits for",
                "This computer",
                "All computers",
                "Use shared daily limit…",
                "Daily limit overridden here. The shared limit is $12.00. This computer uses $15.00.",
            ],
            Self::Shared => vec![
                "Limits for",
                "This computer",
                "All computers",
                "Where it applies",
                "These limits apply unless a computer has its own. Spending totals include all computers.",
                "This computer uses its own daily limit of $15.00.",
                "View override",
            ],
            Self::SharedEdit => vec!["Limits for", "All computers", "Done"],
            Self::NotSent => offline("The change wasn’t sent."),
            Self::Staged => vec![
                "1 unsaved change · All computers",
                "All paid usage · Daily limit: $12.00 → $20.00",
            ],
            Self::OperatorRequired => offline("This copy of Alfonso can’t approve the change."),
            Self::InvalidRequest => offline("The service didn’t accept this change."),
            Self::BadSignature => offline("Alfonso couldn’t verify the confirmation."),
            Self::Approve => [
                &comparison[..],
                &[
                    "Confirm on this computer to save the shared limit.",
                    "Computers that are offline can apply it when they reconnect.",
                    OVERRIDE_HERE,
                ],
            ]
            .concat(),
            Self::Results => vec![
                "Shared budget",
                "Daily limit · All paid usage",
                "$20.00",
                "This computer",
                "Daily limit overridden",
                "This computer now uses $15.00 per day.",
                "Office",
                "Waiting for this computer",
                "Portable",
                "No confirmation yet",
                "Studio",
                "Applied",
                "These are the last results each computer sent. Spending totals are shown separately in Budgets.",
            ],
            Self::Restore => vec![
                "Review 1 change",
                "Remove the override on this computer.",
                "This computer will follow the shared daily limit, including future changes. The monthly limit stays at $30.00.",
            ],
            Self::Stale => stale(CHANGED),
            Self::Offline => [&offline("The hub isn’t available.")[..], &[HUB_DRAFT]].concat(),
            Self::Lost => vec![
                "Did the shared budget change?",
                "The hub didn’t confirm the change.",
                "The shared daily limit may already be $20.00. Try again sends the same change. It won’t replace a newer budget.",
            ],
            Self::Checking | Self::RetryChecking => {
                [&comparison[..], &["Checking the shared budget…"]].concat()
            }
            Self::Signing => [&comparison[..], &["Confirm on this computer…"]].concat(),
            Self::Saving => [&comparison[..], &["Saving the shared budget…"]].concat(),
            Self::Unconfirmed => vec![
                "Did the shared budget change?",
                "The hub didn’t confirm the change.",
                "Check where it applies before making another change.",
            ],
            Self::Conflict => stale("Another change conflicts with this one."),
            Self::Invalidated => stale("The review is no longer current."),
            Self::Matches => offline("The shared budget already matches this change."),
            Self::CheckFailed => offline("Alfonso couldn’t check the current shared budget."),
            Self::PlanFailed => offline("Alfonso couldn’t prepare this change."),
            Self::SignerCancelled => offline("Confirmation was cancelled."),
            Self::SignerFailed => offline("This computer couldn’t confirm the change."),
            Self::Ineligible => offline(crate::source::settings_reads::shared::NOT_SET_UP),
            Self::Flagged => vec![
                "Shared budget",
                "$20.00",
                "Daily limit overridden",
                "Office",
                "Waiting for this computer",
                "Portable",
                "Another change took precedence",
            ],
        }
    }

    /// The dialog's actions, left to right. Pages have none.
    fn actions(self) -> &'static [&'static str] {
        match self {
            Self::Here | Self::Shared | Self::SharedEdit | Self::Staged => &[],
            Self::Approve | Self::Restore => &["Back", "Apply"],
            Self::Results | Self::Flagged => &["Use shared limit here", "Done"],
            Self::Stale | Self::Conflict | Self::Invalidated => {
                &["Back to editing", "Compare changes"]
            }
            Self::Offline
            | Self::CheckFailed
            | Self::NotSent
            | Self::PlanFailed
            | Self::SignerCancelled
            | Self::SignerFailed => &["Back to editing", "Review again"],
            Self::OperatorRequired
            | Self::InvalidRequest
            | Self::BadSignature
            | Self::Matches
            | Self::Ineligible => &["Back to editing"],
            Self::Lost => &["Close", "Try again"],
            Self::Checking | Self::Signing => &["Back"],
            Self::Saving | Self::RetryChecking | Self::Unconfirmed => &["Close"],
        }
    }
}

/// A screen ready to look at. The window lives on the heap, so building and
/// checking a screen keeps no copy of it on the test's stack. A
/// confirmation held open is let go when the screen is dropped, so the
/// approval worker doesn't wait out its timeout.
struct Built {
    w: Box<Window>,
    release: Option<Sender<()>>,
}

impl Drop for Built {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            let _ = release.send(());
        }
    }
}

impl From<Box<Window>> for Built {
    fn from(w: Box<Window>) -> Self {
        Self { w, release: None }
    }
}

/// A window of `size` with the sample replies, moved to the heap.
#[inline(never)]
fn window(size: (f32, f32), outcome: CheckOutcome, samples: Samples) -> Box<Window> {
    Box::new(Window::at_size(outcome, samples, size))
}

#[inline(never)]
fn approvable(size: (f32, f32), outcome: CheckOutcome, samples: Samples) -> (Box<Window>, String) {
    let mut w = window(size, outcome, samples);
    let apply = w.open_review();
    (w, apply)
}

/// The review approved, then the hub's answer `body` to the publication.
#[inline(never)]
fn answered(size: (f32, f32), body: Value) -> Box<Window> {
    let (mut w, apply) = approvable(size, CheckOutcome::Approved, Samples::new());
    Input::Assistive.press(&mut w.rt, &apply);
    let sent = wait_call(&mut w, PUBLISH, 1);
    w.service.reply(sent, Reply::Body(body));
    w
}

/// The review approved and its publication unanswered, with Try again
/// offered.
#[inline(never)]
fn lost(size: (f32, f32)) -> Box<Window> {
    let (w, _) = lose_first(Window::at_size(
        CheckOutcome::Approved,
        Samples::new(),
        size,
    ));
    let mut w = Box::new(w);
    retry_button(&mut w);
    w
}

#[track_caller]
fn frame_is(w: &mut Window, expected: Frame) {
    until(&mut w.rt, "the expected review frame", |rt| {
        frame(&rt.state, expected)
    });
}

/// Waits for the dialog to show `words`, naming what it shows instead.
#[track_caller]
fn dialog_shows(rt: &mut Runtime<App>, words: &str) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    while !dialog_words(rt, words) {
        if std::time::Instant::now() >= deadline {
            let shown: Vec<_> = dialog_elements(rt)
                .into_iter()
                .filter_map(|e| e.text.or(e.label))
                .collect();
            panic!("the dialog never showed {words:?}; it shows {shown:?}");
        }
        rt.frame(1. / 60.);
        thread::sleep(Duration::from_millis(2));
    }
}

/// Edit budget on the Overall row, with `amount` typed over its daily limit
/// and the editor left open.
fn type_day(rt: &mut Runtime<App>, amount: &str) {
    let edit = |rt: &Runtime<App>| {
        element(rt, |e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("budget-shared-edit-") && k.contains("-Overall-"))
        })
    };
    until(rt, "Edit budget on the overall row", |rt| {
        edit(rt).is_some()
    });
    click_control(rt, edit(rt).unwrap());
    let field = |rt: &Runtime<App>| {
        element(rt, |e| {
            e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("budget-shared-field-"))
                && e.label.as_deref() == Some("Daily limit in dollars")
        })
    };
    until(rt, "the daily limit field", |rt| field(rt).is_some());
    click_control(rt, field(rt).unwrap());
    let all = Mods {
        cmd: true,
        ..Mods::default()
    };
    key(rt, Key::Command('a'), all);
    key(rt, Key::Backspace, Mods::default());
    key(rt, Key::Text(amount.into()), Mods::default());
}

fn delivered(key: &RecordKey, targets: Vec<Value>) -> Value {
    json!({"id":key.id(), "digest":key.digest(), "known":true, "kind":"fleet-setting/v1",
        "targets_complete":true, "targets":targets})
}

fn target(id: &str, state: &str) -> Value {
    let mut row = json!({"machine_id":id, "state":state});
    if matches!(state, "applied" | "applied_overridden") {
        row["result_at_ms"] = json!(REGISTERED);
        row["revision"] = json!(1);
    }
    row
}

/// The other computers' names, as the spending report on this connection
/// gives them.
fn names(w: &mut Window) {
    let epoch = w.epoch;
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
            [
                (STUDIO, "Studio"),
                (PORTABLE, "Portable"),
                (OFFICE, "Office"),
            ]
            .into_iter()
            .map(|(id, name)| Computer {
                id: Some(id.into()),
                this: None,
                name: Some(name.into()),
                time_zone: None,
                written_at_ms: Stamp::Absent,
                stale: None,
                limits_match: None,
                differs: None,
            })
            .collect(),
        );
        Shown::apply(&mut s.data.spending, |held| held.take_on(epoch, Ok(read)));
    });
}

/// A published daily limit of $20.00: Studio applied it,
/// Portable hasn't answered, Office can't apply it yet and this
/// computer keeps its own $15.00.
fn results(size: (f32, f32)) -> Box<Window> {
    published_with(
        size,
        vec![
            target(STUDIO, "applied"),
            target(PORTABLE, "pending"),
            json!({"machine_id":OFFICE, "state":"waiting", "reason":"guard_unavailable"}),
            target(MACHINE, "applied_overridden"),
        ],
        &["Studio", "Office", "Portable", "Applied"],
    )
}

/// Two delivery outcomes from `fleet-record-status-v1.2`: Office can't
/// apply the limit yet. On Portable, another change to the same limit
/// replaced this one even though both had the same version number.
fn flagged(size: (f32, f32)) -> Box<Window> {
    let recorded = |id: &str, state: &str, reason: &str| {
        json!({"machine_id":id, "state":state, "reason":reason,
            "result_at_ms":REGISTERED, "revision":1})
    };
    published_with(
        size,
        vec![
            target(MACHINE, "applied_overridden"),
            recorded(OFFICE, "waiting", "guard_unavailable"),
            recorded(PORTABLE, "superseded", "generation_conflict"),
        ],
        &[
            "Waiting for this computer",
            "Another change took precedence",
        ],
    )
}

/// A daily limit of $20.00 published, with `targets` as the delivery
/// snapshot, shown once the dialog has every one of `shown`. The limit
/// starts unset, so the page's status names no earlier record and the
/// dialog reads the published one alone, which is all the snapshot holds.
#[inline(never)]
fn published_with(size: (f32, f32), targets: Vec<Value>, shown: &[&str]) -> Box<Window> {
    let mut samples = Samples::new();
    samples.absent_day();
    samples.status_after_publish = Some(samples.proof());
    let key = samples.key.clone();
    samples.deliveries = Some(json!({"records":[delivered(&key, targets)]}));
    let mut w = window(size, CheckOutcome::Approved, samples);
    names(&mut w);
    pick_shared(&mut w.rt);
    stage(&mut w.rt);
    review(&mut w.rt);
    let apply = ready(&mut w.rt, &w.service);
    Input::Assistive.press(&mut w.rt, &apply);
    w.await_publish("the publication the results describe");
    w.service.answer_publish();
    frame_is(&mut w, Frame::Published);
    let mut applied = Samples::new();
    applied.day(3, 20, Some(15));
    let epoch = w.epoch;
    w.rt.update(|s, _| install_pair(s, epoch, &applied));
    for words in shown {
        dialog_shows(&mut w.rt, words);
    }
    until(&mut w.rt, "Use shared limit here", |rt| {
        element(rt, |e| e.label.as_deref() == Some("Use shared limit here")).is_some()
    });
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

/// The ordinary plan for removing this computer's daily override, which
/// then follows the shared `inherited` amount.
fn answer_restore(rt: &mut Runtime<App>, id: &PlanId, inherited: u64) {
    let mut sample: Value = serde_json::from_str(include_str!(
        "../../../fixtures/config-settings-v1/plan-edit.json"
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

/// A restore: the shared daily limit is now $20.00 and this
/// computer's own $15.00 is to go, from Budgets' own shortcut.
#[inline(never)]
fn restore(size: (f32, f32)) -> Box<Window> {
    let mut samples = Samples::new();
    samples.day(2, 20, Some(15));
    let mut w = window(size, CheckOutcome::Approved, samples);
    let shortcut = control(&mut w.rt, "budget-restore-");
    click(&mut w.rt, shortcut.rect);
    until(&mut w.rt, "the ordinary restore plan", |rt| {
        restore_plan(&rt.state).is_some()
    });
    let plan = restore_plan(&w.rt.state).unwrap().clone();
    answer_restore(&mut w.rt, &plan, 20);
    text(&mut w.rt, "Remove the override on this computer.");
    w
}

/// Each screen is reached by its own function below, so no one stack frame
/// holds the windows of every screen at once.
fn build(shot: Shot, size: (f32, f32)) -> Built {
    match shot {
        Shot::Here => here(size).into(),
        Shot::Shared => shared(size, false).into(),
        Shot::SharedEdit => shared(size, true).into(),
        Shot::Staged => staged(size).into(),
        Shot::OperatorRequired | Shot::InvalidRequest | Shot::BadSignature | Shot::NotSent => {
            rejected_publication(shot, size).into()
        }
        Shot::Approve => approvable(size, CheckOutcome::Approved, Samples::new())
            .0
            .into(),
        Shot::Results => results(size).into(),
        Shot::Flagged => flagged(size).into(),
        Shot::Restore => restore(size).into(),
        Shot::Stale => stale(size).into(),
        Shot::Offline => offline(size).into(),
        Shot::Lost => lost(size).into(),
        Shot::Checking => checking(size).into(),
        Shot::Signing => signing(size, false),
        Shot::Invalidated => signing(size, true),
        Shot::Saving => saving(size).into(),
        Shot::RetryChecking => retry_checking(size, false).into(),
        Shot::Unconfirmed => retry_checking(size, true).into(),
        Shot::Conflict => conflict(size).into(),
        Shot::Matches => already_matches(size).into(),
        Shot::CheckFailed => check_failed(size).into(),
        Shot::PlanFailed => plan_failed(size).into(),
        Shot::SignerCancelled => signer_refused(
            size,
            CheckOutcome::CancelledOrDeclined,
            "Confirmation was cancelled.",
        )
        .into(),
        Shot::SignerFailed => signer_refused(
            size,
            CheckOutcome::Unavailable,
            "This computer couldn’t confirm the change.",
        )
        .into(),
        Shot::Ineligible => ineligible(size).into(),
    }
}

#[inline(never)]
fn here(size: (f32, f32)) -> Box<Window> {
    let mut w = window(size, CheckOutcome::Approved, Samples::new());
    control(&mut w.rt, "budget-restore-");
    w
}

/// A report within both periods, separate from the expired-period examples.
fn report_eleven_dollars(w: &mut Window, local_limit: u64, reached: bool) {
    use alfonso_core::wire::spend_limits::Period;

    w.rt.update(|s, _| {
        Shown::apply(&mut s.data.spending, |held| {
            let status = &mut held.read.as_mut().unwrap().as_mut().unwrap().status;
            let period = |limit, reached| Period {
                priced_nanos: 11_000_000_000,
                limit_nanos: Some(limit),
                reached,
                resets_at_ms: Some(4_102_444_800_000),
                ..Period::default()
            };
            status.overall.day = Some(period(local_limit * 1_000_000_000, reached));
            status.overall.month = Some(period(30_000_000_000, false));
            true
        });
    });
}

/// The service refused a job against this computer's $10 limit. The same
/// $11 of usage is below the shared $12 limit, not a refusal against it.
#[test]
fn shared_budget_overall_uses_the_selected_limit_for_both_columns_and_the_spoken_row() {
    let mut samples = Samples::new();
    samples.day(2, 12, Some(10));
    let mut w = window(SIZES[0], CheckOutcome::Approved, samples);
    let restore = control(&mut w.rt, "budget-restore-");
    report_eleven_dollars(&mut w, 10, true);
    let part = |rt: &Runtime<App>, suffix: &str| {
        let end = format!("-row-overall-{suffix}");
        element(rt, |e| {
            e.key.as_deref().is_some_and(|key| key.ends_with(&end))
        })
    };
    until(&mut w.rt, "the local limit warning", |rt| {
        part(rt, "mark").is_some()
    });
    let local = part(&w.rt, "summary").unwrap().label.unwrap();
    assert!(local.contains("$11.00 of $10.00"), "{local}");
    show_shared(&mut w.rt);
    control(&mut w.rt, "budget-override-");
    let label = part(&w.rt, "summary").unwrap().label.unwrap();
    assert!(
        part(&w.rt, "mark").is_none(),
        "local warning carried into All computers: {label}"
    );
    assert!(label.contains("Today: $11.00 of $12.00"), "{label}");
    assert!(label.contains("This month: $11.00 of $30.00"), "{label}");
    for (period, limit) in [("day", 12.), ("month", 30.)] {
        let bar = part(&w.rt, &format!("{period}-bar")).unwrap();
        let fill = part(&w.rt, &format!("{period}-fill")).unwrap();
        assert!(whole(&bar, SIZES[0]));
        assert!((fill.rect[2] - bar.rect[2] * 11. / limit).abs() <= 1.);
    }
    let here = element(&w.rt, |e| {
        e.label.as_deref() == Some("This computer")
            && e.key
                .as_deref()
                .is_some_and(|k| k.starts_with("budget-scope-"))
    })
    .unwrap();
    click_control(&mut w.rt, here);
    until(&mut w.rt, "the local row again", |rt| {
        part(rt, "mark").is_some()
    });
    assert_eq!(part(&w.rt, "summary").unwrap().label.unwrap(), local);
    assert_eq!(control(&mut w.rt, "budget-restore-").key, restore.key);
    w.no_confirmation();
    assert!(w.publishes().is_empty());
}

/// All computers, with the Overall row's editor open and $20.00 typed when
/// `editing`.
#[inline(never)]
fn shared(size: (f32, f32), editing: bool) -> Box<Window> {
    let mut w = window(size, CheckOutcome::Approved, Samples::new());
    show_shared(&mut w.rt);
    control(&mut w.rt, "budget-override-");
    if editing {
        type_day(&mut w.rt, "20.00");
    }
    w
}

#[inline(never)]
fn stale(size: (f32, f32)) -> Box<Window> {
    let mut w = answered(size, json!({"result":{"outcome":"stale"}}));
    frame_is(&mut w, Frame::Stale(CHANGED));
    w
}

#[inline(never)]
fn offline(size: (f32, f32)) -> Box<Window> {
    let mut w = answered(size, json!({"result":{"outcome":"hub_unavailable"}}));
    frame_is(&mut w, Frame::Offline("The hub isn’t available.", true));
    w
}

/// All computers with $20.00 staged, the review open and its fresh read
/// of the two limits held unanswered.
#[inline(never)]
fn checking(size: (f32, f32)) -> Box<Window> {
    let mut w = window(size, CheckOutcome::Approved, Samples::new());
    show_shared(&mut w.rt);
    w.capture_delivery_baseline(1);
    stage(&mut w.rt);
    w.service.hold_pair(true);
    review(&mut w.rt);
    text(&mut w.rt, "Checking the shared budget…");
    w
}

/// The confirmation on this computer held open; when `retire`, the
/// approval key's registration is then read again, which retires the review.
#[inline(never)]
fn signing(size: (f32, f32), retire: bool) -> Built {
    let (mut w, apply) = approvable(size, CheckOutcome::Approved, Samples::new());
    let release = pause_check(&mut w);
    start_check(&mut w, &apply);
    if retire {
        let mut ticket = None;
        w.rt.update(|s, _| ticket = Some(begin_registration_read(&mut s.data)));
        w.rt.frame(0.);
        let fingerprint = w.fingerprint.clone();
        w.rt.update(|s, _| finish_registration_read(&mut s.data, &ticket.unwrap(), fingerprint));
        until(&mut w.rt, "the retired review", |rt| invalidated(&rt.state));
    }
    Built {
        w,
        release: Some(release),
    }
}

#[inline(never)]
fn saving(size: (f32, f32)) -> Box<Window> {
    let (mut w, apply) = approvable(size, CheckOutcome::Approved, Samples::new());
    Input::Assistive.press(&mut w.rt, &apply);
    w.await_publish("the unanswered publication");
    frame_is(&mut w, Frame::Saving);
    w
}

/// Try again pressed after an unanswered publication, its check still
/// running; when `unsettled`, the window then moves, which cancels the
/// press and leaves nothing to try again.
#[inline(never)]
fn retry_checking(size: (f32, f32), unsettled: bool) -> Box<Window> {
    let mut w = lost(size);
    let retry = retry_button(&mut w);
    Input::Keyboard.press(&mut w.rt, &retry);
    wait_call(&mut w, STATUS, 5);
    frame_is(&mut w, Frame::RetryChecking);
    if unsettled {
        let own = owner(&w.rt.state).unwrap();
        w.rt.update(|s, _| crate::source::settings_reads::shared::window_unsettled(s, own.window));
        frame_is(&mut w, Frame::Unknown);
    }
    w
}

#[inline(never)]
fn conflict(size: (f32, f32)) -> Box<Window> {
    let mut w = answered(
        size,
        json!({"result":{"outcome":"refused", "code":"record_conflict"}}),
    );
    frame_is(
        &mut w,
        Frame::Stale("Another change conflicts with this one."),
    );
    w
}

/// Compare after a stale answer, with the shared limit already at $20.00.
#[inline(never)]
fn already_matches(size: (f32, f32)) -> Box<Window> {
    let mut w = stale(size);
    let mut fresh = w.samples.clone();
    fresh.day(3, 20, Some(15));
    w.service.replace_pair(&fresh);
    button(&mut w.rt, "budget-shared-action-");
    text(&mut w.rt, "The shared budget already matches this change.");
    w
}

/// The review's fresh read gives the two halves of the limits from
/// different generations of the settings, so nothing is verified.
#[inline(never)]
fn check_failed(size: (f32, f32)) -> Box<Window> {
    let mut w = window(size, CheckOutcome::Approved, Samples::new());
    show_shared(&mut w.rt);
    w.capture_delivery_baseline(1);
    stage(&mut w.rt);
    let mut halves = w.samples.clone();
    halves.fleet["base_generation"] = json!(3);
    w.service.replace_pair(&halves);
    review(&mut w.rt);
    text(
        &mut w.rt,
        "Alfonso couldn’t check the current shared budget.",
    );
    w
}

/// The hub's plan names a different value than the change.
#[inline(never)]
fn plan_failed(size: (f32, f32)) -> Box<Window> {
    let mut samples = Samples::new();
    samples.plan["record"]["value_digest"] = json!("0".repeat(64));
    let mut w = window(size, CheckOutcome::Approved, samples);
    show_shared(&mut w.rt);
    w.capture_delivery_baseline(1);
    stage(&mut w.rt);
    review(&mut w.rt);
    text(&mut w.rt, "Alfonso couldn’t prepare this change.");
    w
}

/// Apply pressed and the confirmation on this computer ending in
/// `outcome`, which the dialog explains with `words`.
#[inline(never)]
fn signer_refused(size: (f32, f32), outcome: CheckOutcome, words: &str) -> Box<Window> {
    let (mut w, apply) = approvable(size, outcome, Samples::new());
    Input::Assistive.press(&mut w.rt, &apply);
    text(&mut w.rt, words);
    w
}

#[inline(never)]
fn ineligible(size: (f32, f32)) -> Box<Window> {
    let mut w = window(size, CheckOutcome::Approved, Samples::new());
    show_shared(&mut w.rt);
    w.capture_delivery_baseline(1);
    stage(&mut w.rt);
    // The approval key's registration is read again and is gone.
    w.rt.update(|s, _| {
        let ticket = begin_registration_read(&mut s.data);
        let keys = &mut s.data.approval_keys;
        keys.registration
            .local_status_finished(&ticket, Ok(LocalStatus::Absent { computer: None }));
        keys.shared_reviews.observe_registration(&keys.registration);
    });
    review(&mut w.rt);
    frame_is(
        &mut w,
        Frame::Offline(crate::source::settings_reads::shared::NOT_SET_UP, false),
    );
    w
}

#[inline(never)]
fn staged(size: (f32, f32)) -> Box<Window> {
    let mut w = window(size, CheckOutcome::Approved, Samples::new());
    show_shared(&mut w.rt);
    stage(&mut w.rt);
    control(&mut w.rt, "budget-shared-review-");
    control(&mut w.rt, "budget-shared-discard-");
    w.no_confirmation();
    w
}

#[inline(never)]
fn rejected_publication(shot: Shot, size: (f32, f32)) -> Box<Window> {
    let mut samples = Samples::new();
    samples.refuse_route = shot == Shot::NotSent;
    let (mut w, apply) = approvable(size, CheckOutcome::Approved, samples);
    if shot == Shot::BadSignature {
        // Model a replacement between review and confirmation. Both stores
        // are in memory; the registration still identifies the original.
        w.rt.update(|s, _| {
            let keys = &mut s.data.approval_keys;
            let memory = MemoryStore::default();
            let form = KeyForm::P256;
            let guard = GuardKind::PasswordOnly;
            memory
                .open(form, guard)
                .make_approval_if_absent(&store::slot())
                .unwrap();
            keys.opener = store::Opener::Memory(memory, form, guard);
            let check = keys.store.check_in_memory.take();
            keys.store = store::Store::default();
            keys.store.check_in_memory = check;
        });
    }
    Input::Keyboard.press(&mut w.rt, &apply);
    let refusal = match shot {
        Shot::OperatorRequired => Some("module_refused"),
        Shot::InvalidRequest => Some("wrong_payload_digest"),
        Shot::BadSignature | Shot::NotSent => None,
        _ => unreachable!(),
    };
    if let Some(name) = refusal {
        let sent = wait_call(&mut w, PUBLISH, 1);
        let records: Value = serde_json::from_str(include_str!(
            "../../../fixtures/fleet-setting-publish-v1.3/cases.json"
        ))
        .unwrap();
        let case = records["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap();
        let error = &case["reply"]["error"];
        w.service.reply(
            sent,
            Reply::Refusal(subc_protocol::ErrorBody::new(
                error["code"].as_str().unwrap(),
                error["message"].as_str().unwrap(),
            )),
        );
    }
    dialog_shows(&mut w.rt, shot.words()[1]);
    w.check_prompt();
    assert_eq!(w.publishes().len(), usize::from(refusal.is_some()));
    w
}

/// A control on the review's foot, or on the restore review's.
fn is_action(key: &str) -> bool {
    key == "budget-shared-back"
        || key == APPLY
        || key == BACK
        || (["budget-shared-action-", "budget-results-"]
            .iter()
            .any(|prefix| key.starts_with(prefix))
            && !key.starts_with("budget-results-targets-"))
}

/// The dialog's actions, left to right.
fn actions(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let mut found: Vec<_> = dialog_elements(rt)
        .into_iter()
        .filter(|e| e.key.as_deref().is_some_and(is_action))
        .collect();
    found.sort_by(|a, b| a.rect[0].total_cmp(&b.rect[0]));
    found
}

/// Budgets' own controls for the shared limits, near the top of the page:
/// the scope choice and what stands beside it, the override's link, the
/// Overall row's Edit budget, and the open editor's fields and Done.
fn page_controls(rt: &Runtime<App>) -> Vec<ElementInfo> {
    let mut found: Vec<_> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting)
        .filter(|e| {
            e.key.as_deref().is_some_and(|key| {
                [
                    "budget-scope-",
                    "budget-restore-",
                    "budget-where-it-applies-",
                    "budget-override-",
                    "budget-shared-field-",
                    "budget-shared-done-",
                    "budget-shared-discard-",
                    "budget-shared-review-",
                ]
                .iter()
                .any(|prefix| key.starts_with(prefix))
                    || (key.starts_with("budget-shared-edit-") && key.contains("-Overall-"))
            })
        })
        .collect();
    found.sort_by(|a, b| {
        (a.rect[1], a.rect[0])
            .partial_cmp(&(b.rect[1], b.rect[0]))
            .unwrap()
    });
    found
}

fn whole(e: &ElementInfo, size: (f32, f32)) -> bool {
    let [x, y, w, h] = e.rect;
    let [vx, vy, vw, vh] = e.visible;
    (x - vx).abs() <= 0.5
        && (y - vy).abs() <= 0.5
        && (w - vw).abs() <= 0.5
        && (h - vh).abs() <= 0.5
        && x >= -0.5
        && y >= -0.5
        && x + w <= size.0 + 0.5
        && y + h <= size.1 + 0.5
        && !e.text_cut
}

fn overlap(a: [f32; 4], b: [f32; 4]) -> bool {
    let across = (a[0] + a[2]).min(b[0] + b[2]) - a[0].max(b[0]);
    let down = (a[1] + a[3]).min(b[1] + b[3]) - a[1].max(b[1]);
    across > 0.5 && down > 0.5
}

/// Presses Tab, the keyboard alone, until it is in `key`.
fn tab_to(rt: &mut Runtime<App>, key: &str) -> bool {
    for _ in 0..60 {
        if element(rt, |e| e.focused).and_then(|e| e.key).as_deref() == Some(key) {
            return true;
        }
        rt.key(KeyEvent {
            key: Key::Tab,
            mods: Mods::default(),
        });
        settle(rt, 2);
    }
    false
}

/// The delivery rows: This computer first, then the others by name, each
/// with its own state, and none of the earlier sentences the confirmed
/// wording replaced.
fn check_results(rt: &Runtime<App>, size: (f32, f32), at: &str) {
    let elements = dialog_elements(rt);
    let rows: Vec<_> = elements.iter().filter(|e| e.role == "listitem").collect();
    let mut order = Vec::new();
    for row in &rows {
        let inside: Vec<_> = elements
            .iter()
            .filter(|e| under(&e.path, &row.path))
            .filter_map(|e| e.text.as_deref())
            .collect();
        order.push((row.rect[1], inside));
    }
    order.sort_by(|a, b| a.0.total_cmp(&b.0));
    let order: Vec<_> = order.into_iter().map(|(_, words)| words).collect();
    assert_eq!(
        order,
        [
            vec![
                "This computer",
                "This computer now uses $15.00 per day.",
                "Daily limit overridden"
            ],
            vec!["Office", "Waiting for this computer"],
            vec!["Portable", "No confirmation yet"],
            vec!["Studio", "Applied"],
        ],
        "{at}: delivery rows"
    );
    for drawn_only in [
        "The budget applies after installation.",
        "Uses $15.00 per day and the shared monthly limit.",
    ] {
        assert!(!dialog_words(rt, drawn_only), "{at}: {drawn_only}");
    }
    for id in [MACHINE, STUDIO, PORTABLE, OFFICE] {
        assert!(!dialog_words(rt, id), "{at}: a computer's id is shown");
    }
    nothing_touches::assert_group_headings_keep_clear(rt, size, at, |words| {
        words == "Daily limit · All paid usage"
    });
}

/// The screen shows its confirmed words, each control whole and apart from
/// the others, and Tab reaches every one of them.
fn check(shot: Shot, size: (f32, f32), rt: &mut Runtime<App>) {
    let at = format!("{} at {}x{}", shot.name(), size.0, size.1);
    let dialog = !shot.is_page();
    assert_eq!(
        element(rt, |e| e.key.as_deref() == Some(crate::dialog::SURFACE)).is_some(),
        dialog,
        "{at}: a dialog is open"
    );
    for words in shot.words() {
        let shown = if dialog {
            dialog_words(rt, words)
        } else {
            has_text(rt, words)
        };
        assert!(shown, "{at}: {words:?} isn't shown");
    }
    let controls = if dialog {
        let found = actions(rt);
        let labels: Vec<_> = found
            .iter()
            .map(|e| e.label.clone().unwrap_or_default())
            .collect();
        assert_eq!(labels, shot.actions(), "{at}: actions");
        for e in dialog_elements(rt).iter().filter(|e| e.text.is_some()) {
            assert!(whole(e, size), "{at}: {:?} is cut or out of sight", e.text);
        }
        found
    } else {
        let found = page_controls(rt);
        assert!(found.len() >= 3, "{at}: Budgets' shared controls");
        found
    };
    for (i, control) in controls.iter().enumerate() {
        assert!(
            whole(control, size),
            "{at}: {:?} is cut or out of sight",
            control.key
        );
        for other in &controls[i + 1..] {
            assert!(
                !overlap(control.rect, other.rect),
                "{at}: {:?} overlaps {:?}",
                control.key,
                other.key
            );
        }
    }
    if shot == Shot::Results {
        check_results(rt, size, &at);
    }
    for control in controls {
        let key = control.key.unwrap();
        assert!(tab_to(rt, &key), "{at}: Tab never reaches {key}");
    }
}

fn check_all(shots: &[Shot]) {
    for &shot in shots {
        for size in SIZES {
            let mut built = build(shot, size);
            check(shot, size, &mut built.w.rt);
        }
    }
}

#[test]
fn shared_budget_scenes_budgets_pages_keep_their_words_and_controls() {
    check_all(&Shot::DRAWN[..3]);
    check_all(&[Shot::Staged]);
}

#[test]
fn shared_budget_scenes_drawn_dialogs_keep_their_words_and_controls() {
    check_all(&Shot::DRAWN[3..]);
}

#[test]
fn shared_budget_scenes_progress_dialogs_keep_their_words_and_controls() {
    check_all(&Shot::PROGRESS);
}

#[test]
fn shared_budget_scenes_rejections_keep_their_words_and_controls() {
    let _apart = alfonso_core::approval_registration::first_allow::switch(false);
    check_all(&Shot::REJECTIONS);
}

#[test]
fn shared_budget_scenes_flagged_delivery_words_keep_their_controls() {
    check_all(&[Shot::Flagged]);
}

/// The screens `filter` names, a comma-separated list of names, in their
/// usual order; every screen when there is no filter. A filter that names
/// no screen, or a name no screen has, is refused rather than drawing
/// nothing.
fn chosen(filter: Option<&str>) -> Result<Vec<Shot>, String> {
    let every: Vec<Shot> = Shot::DRAWN
        .into_iter()
        .chain(Shot::PROGRESS)
        .chain(Shot::REJECTIONS)
        .chain([Shot::Staged])
        .chain([Shot::Flagged])
        .collect();
    let Some(filter) = filter else {
        return Ok(every);
    };
    let known = || {
        every
            .iter()
            .map(|shot| shot.name())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let names: Vec<&str> = filter
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        return Err(format!(
            "SHARED_BUDGET_SHOTS names no screen; the screens are: {}",
            known()
        ));
    }
    let unknown: Vec<&str> = names
        .iter()
        .copied()
        .filter(|name| every.iter().all(|shot| shot.name() != *name))
        .collect();
    if !unknown.is_empty() {
        return Err(format!(
            "SHARED_BUDGET_SHOTS names no screen called {unknown:?}; the screens are: {}",
            known()
        ));
    }
    Ok(every
        .into_iter()
        .filter(|shot| names.contains(&shot.name()))
        .collect())
}

#[test]
fn shared_budget_scenes_capture_filter_refuses_unknown_or_empty_names() {
    assert_eq!(chosen(None).unwrap().len(), 28);
    assert_eq!(
        chosen(Some("lost, results")).unwrap(),
        [Shot::Results, Shot::Lost]
    );
    for refused in ["", " , ", "result", "results,approved"] {
        assert!(
            chosen(Some(refused)).is_err(),
            "{refused:?} was taken as a filter"
        );
    }
}

/// Writes `<name>-<width>.png` and `<name>-<width>.json` for every screen
/// at every size into the folder `SHARED_BUDGET_CAPTURE` names: the
/// picture, and each element's laid-out box in window points with its key,
/// role, words and label. `SHARED_BUDGET_SHOTS`, a comma-separated list of
/// names, draws only those.
#[test]
#[ignore = "writes pictures and needs an off-screen GPU"]
fn capture_shared_budget_scenes() {
    let out = PathBuf::from(
        std::env::var_os("SHARED_BUDGET_CAPTURE").expect("set SHARED_BUDGET_CAPTURE to a folder"),
    );
    let filter = std::env::var("SHARED_BUDGET_SHOTS").ok();
    let shots = chosen(filter.as_deref()).unwrap_or_else(|refused| panic!("{refused}"));
    std::fs::create_dir_all(&out).unwrap();
    for shot in shots {
        for size in SIZES {
            let mut built = build(shot, size);
            let stem = format!("{}-{}", shot.name(), size.0);
            capture(&mut built.w.rt, size, &out, &stem);
        }
    }
}

#[test]
#[ignore = "writes pictures and needs an off-screen GPU"]
fn capture_shared_budget_spending() {
    let out = PathBuf::from(std::env::var_os("SHARED_BUDGET_CAPTURE").unwrap());
    std::fs::create_dir_all(&out).unwrap();
    for shot in [Shot::Here, Shot::Shared, Shot::SharedEdit, Shot::Staged] {
        for size in SIZES {
            // Each capture uses a new renderer, so it needs a fresh window
            // that hasn't already uploaded its glyphs to another renderer.
            let mut built = build(shot, size);
            report_eleven_dollars(&mut built.w, 15, false);
            let stem = format!("{}-{}", shot.name(), size.0);
            capture(&mut built.w.rt, size, &out, &stem);
            built.w.no_confirmation();
            assert!(built.w.publishes().is_empty());
        }
    }
}

pub(super) fn capture(rt: &mut Runtime<App>, size: (f32, f32), out: &Path, stem: &str) {
    // Nothing under the pointer takes a hover fill in the picture.
    rt.pointer_leave();
    settle(rt, 6);
    let (width, height) = (size.0 as u32, size.1 as u32);
    let pixels = Pictures::sized(width, height).capture(rt);
    write_png(&out.join(format!("{stem}.png")), width, height, &pixels).unwrap();
    let elements: Vec<Value> = rt
        .elements()
        .into_iter()
        .filter(|e| !e.exiting && e.opacity > 0.05 && e.rect[2] > 0. && e.rect[3] > 0.)
        .map(|e| {
            json!({"key": e.key, "role": e.role, "text": e.text, "label": e.label,
                "rect": e.rect, "visible": e.visible, "focusable": e.focusable,
                "text_cut": e.text_cut, "path": e.path, "fill": e.fill.a > 0.03,
                "border": e.border_color.is_some_and(|c| c.a > 0.03)})
        })
        .collect();
    let surface = element(rt, |e| e.key.as_deref() == Some(crate::dialog::SURFACE));
    let frame = json!({"width": width, "height": height, "scale": 1,
        "dialog": surface.map(|e| e.rect), "elements": elements});
    std::fs::write(
        out.join(format!("{stem}.json")),
        serde_json::to_vec(&frame).unwrap(),
    )
    .unwrap();
}
