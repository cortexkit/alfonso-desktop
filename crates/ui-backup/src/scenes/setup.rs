//! Sample setup states for drawing without a daemon. The restore page and the
//! computers that fell out of the backup are filled from saved Backup and
//! Restore replies.

use alfonso_core::panes::backup::attempt::{Press, Standing};
use alfonso_core::panes::backup::setup::{
    ComputerState, First, Offer, PairedComputer, Reason, Setup, Start, State,
};

use alfonso_core::wire::backup;
use serde_json::json;

use super::{SAMPLED, story};
use crate::{
    self as place,
    setup::{Choice, Opened},
};
use alfonso_desktop::dialog::Dialog;
use alfonso_desktop::source::backup::Peer;
use alfonso_desktop::state::App;
use alfonso_desktop::views::Component;

const MINUTE: i64 = 60_000;
const DEADLINE: i64 = SAMPLED + (6 * 60 + 32) * MINUTE;
const DECEMBER_3: i64 = 1_827_792_000_000;
const DAY: i64 = 24 * 60 * MINUTE;
const JOIN_NOW: i64 = DECEMBER_3 + 19 * DAY + 12 * 60 * MINUTE;
const JOIN_LAST_SEEN: i64 = JOIN_NOW - (2 * 60 + 48) * MINUTE;
const JOIN_DEADLINE: i64 = JOIN_NOW + DAY + (2 * 60 + 32) * MINUTE;
/// The sample's paired computer: its pairing's fingerprint and the fleet's
/// id for it.
const PEER: &str = "sample-peer";
const PEER_MACHINE: &str = "sample-peer-machine";
const LONG_NAME: &str = "OperationsAndContinuityReviewWorkstation OperationsAndContinuityReviewWorkstation OperationsAndContinuityReviewWorkstation";

pub(super) fn same_name(s: &mut App) {
    use alfonso_core::wire::computers::{Device, Inventory};
    show(s, "other-dialog");
    let here = "14ee112214ee112214ee112214ee1122";
    let there = "28dd334428dd334428dd334428dd3344";
    let name = "Studio";
    s.data.computers.inventory = Some(Inventory {
        fingerprint: Some(here.into()),
        name: Some(name.into()),
        devices: vec![Device {
            fingerprint: there.into(),
            name: Some(name.into()),
            class: "computer".into(),
            trust: Some("verified".into()),
            ..Device::default()
        }],
        ..Inventory::default()
    });
    let held = &mut *s.data.backup;
    held.peers.remove(PEER);
    held.peers.insert(
        there.into(),
        Peer {
            machine: None,
            name: name.into(),
            reachable: true,
            standing: Standing::seeded(
                Setup {
                    state: State::WaitingForPerson,
                    ..Setup::default()
                },
                false,
            ),
        },
    );
    for row in held.computers.iter_mut().flatten() {
        row.name = Some(name.into());
        row.machine = None;
        row.fingerprint = Some(if row.this_computer { here } else { there }.into());
    }
    let pane = s
        .shown_panes(s.windows.first_id())
        .into_iter()
        .find_map(|(pane, component)| (component == Component::Backup).then_some(pane))
        .unwrap();
    *s.windows.scene_mut().dialog = Some(Dialog::Of(Box::new(Opened::sample(
        pane,
        there.into(),
        name.into(),
    ))));
}

/// The `setup` of the recorded overview `name` of a computer that fell out of
/// the backup.
fn recorded(name: &str) -> Setup {
    let all: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/engram-backup-join-v1/way-back.json"
    ))
    .expect("the pinned samples of the way back are JSON");
    let reply = serde_json::to_vec(&all[name]["reply"]).unwrap();
    backup::body::<backup::Overview>(&reply, name)
        .expect("a pinned sample decodes")
        .setup
        .expect("the sample carries a setup")
}

/// The whole recorded overview of `copied.json` for `name`, as engram sent it.
fn recorded_copied_overview(name: &str) -> backup::Overview {
    let all: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/engram-backup-join-v1/copied.json"
    ))
    .expect("the pinned samples of copied are JSON");
    let reply = serde_json::to_vec(&all[name]["reply"]).unwrap();
    backup::body::<backup::Overview>(&reply, name).expect("a pinned copied sample decodes")
}

fn recorded_copied(name: &str) -> Setup {
    recorded_copied_overview(name)
        .setup
        .expect("the copied sample carries a setup")
}

/// What engram says of a computer whose account was deleted: backup can be
/// turned on as on a new one.
fn recorded_account_gone() -> backup::Overview {
    let all: serde_json::Value = serde_json::from_slice(include_bytes!(
        "../../../../fixtures/engram-backup-enable-v1/account-gone.json"
    ))
    .expect("the pinned samples of a deleted account are JSON");
    let reply = serde_json::to_vec(&all["replies"]["overview_off"]["reply"]).unwrap();
    backup::body::<backup::Overview>(&reply, "overview").expect("the pinned sample decodes")
}

/// A computer whose attempt with `asked` ended because the two know different
/// histories of the account, as engram's replies told this app about it.
/// `computers` is the list after that, or none while it isn't there yet.
fn disagreed(before: Setup, asked: &str, computers: Option<Vec<PairedComputer>>) -> Standing {
    let ended = recorded("overview_removed_computers_disagree");
    let key = ended.request_key.clone().unwrap();
    let mut standing = Standing::default();
    standing.notice(Some(before));
    let press = Press::Start(Start::Join {
        computer: asked.into(),
    });
    let call = standing
        .press(press, || key)
        .expect("no other call of the scene is out");
    let _ = standing.answered(&call, Ok(ended.clone()));
    if computers.is_some() {
        standing.notice(Some(Setup { computers, ..ended }));
    }
    standing
}

pub(crate) fn show(s: &mut App, scene: &str) {
    if !s.sample() {
        return;
    }
    let first = First {
        name: Some("Studio".into()),
        fingerprint: None,
        since_ms: Some(DECEMBER_3),
    };
    // A computer that was in the backup before.
    let back = scene.starts_with("back-");
    let join = back || scene.starts_with("join-");
    let mut setup = Setup {
        offer: Some(Offer {
            currency: "USD".into(),
            storage_per_gb_month_nanos: 15_000_000,
            credit_nanos: Some(5_000_000_000),
        }),
        ..Setup::default()
    };
    match scene {
        "off" | "other-off" | "other-dialog" => {}
        "off-declined" => setup.reason = Some(Reason::Declined),
        "off-cannot-ask" => {
            alfonso_desktop::ui::setup_offer::show_as_required(s);
            setup.reason = Some(Reason::NobodyCanConfirm);
        }
        "account-gone" => {
            setup = recorded_account_gone().setup.expect("the sample has one");
        }
        "needs-key" => setup.state = State::NeedsRecoveryKey,
        "waiting" => {
            setup.state = State::WaitingForPerson;
            setup.confirm_by_ms = Some(DEADLINE);
            setup.first_computer = Some(first.clone());
        }
        "setting-up" => setup.state = State::SettingUp,
        "needs-approval" | "unknown-computer" | "long" => {
            setup.state = State::NeedsApproval;
            setup.first_computer = Some(if scene == "long" {
                First {
                    name: Some(LONG_NAME.into()),
                    fingerprint: None,
                    ..first.clone()
                }
            } else {
                first.clone()
            });
            setup.computers = Some(Vec::new());
        }
        "failed" => {
            setup.state = State::Failed;
            setup.reason = Some(Reason::CloudUnavailable);
        }
        "first-run" => setup.state = State::On,
        "join-ready" | "join-declined" | "join-ready-dialog" => {
            setup.state = State::NeedsApproval;
            setup.first_computer = Some(first.clone());
            setup.computers = Some(vec![paired("studio", "Studio", ComputerState::Ready, None)]);
            if scene == "join-declined" {
                setup.reason = Some(Reason::Declined);
            }
        }
        "join-away" => {
            setup.state = State::NeedsApproval;
            setup.first_computer = Some(first.clone());
            setup.computers = Some(vec![paired(
                "studio",
                "Studio",
                ComputerState::Away,
                Some(JOIN_LAST_SEEN),
            )]);
        }
        "join-away-two" | "join-away-three" => {
            setup.state = State::NeedsApproval;
            setup.first_computer = Some(first.clone());
            let mut computers = vec![
                paired(
                    "studio",
                    "Studio",
                    ComputerState::Away,
                    Some(JOIN_LAST_SEEN),
                ),
                paired(
                    "mini",
                    "Mini",
                    ComputerState::Away,
                    Some(JOIN_LAST_SEEN - DAY),
                ),
            ];
            if scene == "join-away-three" {
                computers.push(paired("desk", "Desk", ComputerState::Away, None));
            }
            setup.computers = Some(computers);
        }
        "join-unavailable" | "join-unavailable-and-away" => {
            setup.state = State::NeedsApproval;
            setup.first_computer = Some(first.clone());
            let mut computers = Vec::new();
            if scene == "join-unavailable-and-away" {
                computers.push(paired(
                    "studio",
                    "Studio",
                    ComputerState::Away,
                    Some(JOIN_LAST_SEEN),
                ));
            }
            computers.push(paired("mini", "Mini", ComputerState::Unavailable, None));
            setup.computers = Some(computers);
        }
        "back-removed" | "back-disagree" | "back-disagree-old" | "back-disagree-only" => {
            setup = recorded("overview_removed_computers");
            if scene != "back-removed" && scene != "back-disagree-only" {
                // Another computer is there to try next.
                setup.computers.as_mut().unwrap()[1].state = ComputerState::Ready;
            }
        }
        "back-keys" => setup = recorded("overview_keys_lost"),
        "back-waiting" => setup = recorded("overview_removed_backup_waits"),
        "back-alone" => setup = recorded("overview_keys_lost_alone"),
        "back-replacing" => setup = recorded("overview_replacing"),
        "back-too-often" => {
            setup.state = State::SettingUp;
            setup.reason = Some(Reason::AskedTooOften);
            setup.retry_at_ms = Some(JOIN_NOW + 20 * MINUTE);
        }
        "copied" => setup = recorded_copied("overview_copied"),
        "copied-waiting" => setup = recorded_copied("overview_copied_question"),
        "copied-declined" => setup = recorded_copied("overview_copied_declined"),
        "copied-nobody-can-confirm" => {
            setup = recorded_copied("overview_copied_nobody_can_confirm");
        }
        "copied-dialog" | "copied-long-dialog" => {
            setup = recorded_copied("overview_copied");
        }
        "back-removed-away" | "back-dialog" => {
            setup.state = State::Removed;
            let state = if scene == "back-removed-away" {
                ComputerState::Away
            } else {
                ComputerState::Ready
            };
            setup.computers = Some(vec![paired(
                "studio",
                "Studio",
                state,
                Some(JOIN_LAST_SEEN),
            )]);
        }
        "join-looking" => {
            setup.state = State::NeedsApproval;
            setup.first_computer = Some(first.clone());
        }
        "join-pair" | "join-pair-unnamed" => {
            setup.state = State::NeedsApproval;
            setup.first_computer = Some(First {
                name: (scene == "join-pair").then(|| "Studio".into()),
                fingerprint: None,
                ..first.clone()
            });
            setup.computers = Some(Vec::new());
        }
        "join-waiting" => {
            setup.state = State::WaitingForPerson;
            setup.confirm_by_ms = Some(JOIN_DEADLINE);
            setup.first_computer = Some(first.clone());
            setup.computers = Some(vec![paired("studio", "Studio", ComputerState::Ready, None)]);
            setup.waiting_for = Some("Studio".into());
        }
        "join-interrupted" => {
            setup.state = State::SettingUp;
            setup.reason = Some(Reason::ComputerAway);
            setup.first_computer = Some(first.clone());
            setup.computers = Some(vec![paired("studio", "Studio", ComputerState::Away, None)]);
            setup.waiting_for = Some("Studio".into());
        }
        _ => panic!("unknown backup setup scene {scene}"),
    }
    let copied = scene.starts_with("copied");
    let other = matches!(
        scene,
        "other-off"
            | "other-dialog"
            | "long"
            | "join-ready-dialog"
            | "back-dialog"
            | "copied-dialog"
            | "copied-long-dialog"
    );
    if other || back || setup.state == State::On {
        story(s, "rest");
        if back && !other {
            let overview = s.data.backup.overview.as_mut().unwrap();
            overview.state = alfonso_core::wire::backup::State::Failing;
            overview.code = None;
            overview.last_backup_at = Some(JOIN_NOW - 3 * DAY);
        }
        if setup.state == State::On {
            first_backup(s);
        }
    } else {
        s.show_view_keyed(alfonso_core::panes::backup::TITLE);
    }
    if scene == "waiting" {
        s.pin_sample_time(DEADLINE - MINUTE);
    } else if join || copied {
        s.pin_sample_time(JOIN_NOW);
    } else if setup.state == State::NeedsApproval {
        s.pin_sample_time(DECEMBER_3 + 19 * DAY);
    }
    let asked = matches!(
        scene,
        "waiting" | "setting-up" | "join-waiting" | "join-interrupted" | "copied-waiting"
    );
    let standing = if scene.starts_with("back-disagree") {
        let computers = setup.computers.clone().unwrap();
        let asked = computers[0].id.clone();
        // The old list stays, with its button off, until the new one comes.
        let after = (scene != "back-disagree-old").then_some(computers);
        disagreed(setup.clone(), &asked, after)
    } else if scene == "copied-declined" {
        // Drawn right after the answer, while the button still rests off.
        let mut standing = Standing::default();
        standing.notice_at(Some(setup.clone()), std::time::Instant::now());
        standing
    } else {
        Standing::seeded(setup.clone(), asked)
    };
    if other {
        let name = match scene {
            "long" | "copied-long-dialog" => LONG_NAME,
            "join-ready-dialog" | "back-dialog" => "Laptop",
            "copied-dialog" => "studio",
            _ => "Test VM",
        };
        let held = &mut *s.data.backup;
        let row = held
            .computers
            .iter_mut()
            .flatten()
            .find(|computer| !computer.this_computer)
            .expect("the backup page has a sample peer");
        row.name = Some(name.into());
        row.machine = Some(PEER_MACHINE.into());
        held.peers.insert(
            PEER.into(),
            Peer {
                machine: Some(PEER_MACHINE.into()),
                name: name.into(),
                reachable: true,
                standing,
            },
        );
        if matches!(
            scene,
            "other-dialog"
                | "long"
                | "join-ready-dialog"
                | "back-dialog"
                | "copied-dialog"
                | "copied-long-dialog"
        ) {
            let pane = s
                .shown_panes(s.windows.first_id())
                .into_iter()
                .find_map(|(pane, component)| (component == Component::Backup).then_some(pane))
                .expect("the sample shows the Backup & Restore place");
            *s.windows.scene_mut().dialog = Some(Dialog::Of(Box::new(Opened::sample(
                pane,
                PEER.into(),
                name.into(),
            ))));
        }
    } else {
        let held = &mut *s.data.backup;
        held.setup = standing;
        if copied {
            // The recorded overview beside `setup`: `failing` with engram's
            // own sentence, as this computer sends it.
            let mut overview = match scene {
                "copied-waiting" => recorded_copied_overview("overview_copied_question"),
                "copied-declined" => recorded_copied_overview("overview_copied_declined"),
                "copied-nobody-can-confirm" => {
                    recorded_copied_overview("overview_copied_nobody_can_confirm")
                }
                _ => recorded_copied_overview("overview_copied"),
            };
            overview.setup = Some(setup.clone());
            held.overview = Some(overview);
        } else if scene == "account-gone" {
            held.overview = Some(recorded_account_gone());
        } else if setup.state != State::On && !back {
            // What engram says of the rest while backup is off.
            held.overview = Some(
                serde_json::from_value::<backup::Overview>(json!({
                    "state": "off", "sentence": "Backup is off on this computer.",
                }))
                .expect("the sample overview reads"),
            );
        }
        if let Some(overview) = held.overview.as_mut() {
            let before = setup.state.before_the_first();
            overview.setup = Some(setup);
            if before {
                super::outside_a_backup(held);
            }
        }
    }
    s.windows
        .scene_mut()
        .of_mut::<place::State>()
        .view
        .setup_choice = Choice {
        unknown_computer: scene == "unknown-computer",
        ..Choice::default()
    };
}

fn paired(id: &str, name: &str, state: ComputerState, last_seen_ms: Option<i64>) -> PairedComputer {
    PairedComputer {
        id: id.into(),
        name: Some(name.into()),
        state,
        last_seen_ms,
    }
}

fn first_backup(s: &mut App) {
    let held = &mut *s.data.backup;
    held.points = Some(Vec::new());
    held.history = Some(Vec::new());
    if let Some(overview) = held.overview.as_mut() {
        overview.last_backup_at = None;
    }
    for computer in held.computers.iter_mut().flatten() {
        computer.last_backup_at = None;
        computer.last_generation = None;
        computer.restore_points = Some(0);
    }
    if let Some(usage) = held.usage.as_mut() {
        usage.used_bytes = usage.recovery_copy_bytes;
        usage.live_bytes = Some(0);
        usage.deleting_bytes = Some(0);
        usage.abandoned_kept_bytes = Some(0);
    }
    s.windows.scene_mut().of_mut::<place::State>().view.pick = None;
}
