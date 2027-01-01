//! Pairing this app with a computer this one is paired with. This computer
//! confirms the app, so the press asks it to open the attempt for the app's
//! own key; when it can't be asked, nothing starts and the place says why.
//! An attempt that ends unpaired says what really happened.

use alfonso_core::panes::computers::desktop::{Action, cant_ask};
use alfonso_fed::{
    NotGrantedReason, PairingFailure, PairingOutcome, PairingState, PairingTarget, PublicKey,
    RuntimeState,
};

use super::*;
use crate::source::desktop_account::Driver;

mod onward;

const HERE: &str = "Test station";
const NAME: &str = "Test workshop";
const CONNECTING: &str = "Connecting this app to Test workshop…";
const REFUSED: &str = "Test workshop didn’t let this app in. Nothing was paired.";

fn target_key() -> PublicKey {
    PublicKey::try_from_bytes([9; 32]).unwrap()
}

fn joined(pairing: Option<PairingState>) -> RuntimeState {
    RuntimeState::Joined {
        device_list_revision: 1,
        pairing,
    }
}

/// The test computer, listed by Callosum in `state` and by the account as
/// one to pair with, under the fingerprint of the account's key for it, so
/// the two lists name the same computer.
fn readings_of(s: &mut App, target: &str, state: &str) {
    crate::pane_alone(s, Component::Computers);
    s.data.computers.apply_read(Ok((
        Candidates {
            registry: "synced".into(),
            automatic_shares: None,
            devices: vec![Candidate {
                fingerprint: target.into(),
                name: NAME.into(),
                platform: "linux".into(),
                state: state.into(),
                online: None,
                last_seen_ms: None,
            }],
        },
        vec![],
    )));
    let mut computer = device(target, NAME, "computer");
    computer.remote_pairing = Some(RemotePairing {
        confirm_classes: vec!["app".into()],
        confirmed_devices: vec![],
        one_app: false,
    });
    s.data.computers.inventory = Some(Inventory {
        fingerprint: Some("11111111111111111111111111111111".into()),
        name: Some(HERE.into()),
        devices: vec![computer],
        unpaired_hub: None,
        local_network_refused: false,
        ..Inventory::default()
    });
}

/// The window with this app joined to the account; `own` is the key the
/// account library gave for this app, if it gave one.
fn pairing_window(seen: &CallsSeen, state: &str, own: Option<&str>) -> Runtime<App> {
    pairing_window_in((1220., 1100.), seen, state, own)
}

#[test]
fn computers_pair_again_opens_the_old_steps_without_sending() {
    use alfonso_core::panes::computers::{PAIR_AGAIN, pairing_ended};

    let seen = CallsSeen::default();
    let mut rt = pairing_window(&seen, "paired", Some("this-app"));
    rt.update(|s, _| {
        s.panes
            .computers
            .account
            .report_missing_pairing_for_test(target_key().fingerprint())
    });
    let sentence = pairing_ended(NAME);
    wait_until(&mut rt, &sentence, |rt| top_of(rt, &sentence).is_some());
    let button = labelled(&rt, PAIR_AGAIN).expect("Pair again is shown");
    click(&mut rt, button);
    wait_until(&mut rt, "pairing steps", |rt| {
        labelled(rt, "Pair this app").is_some()
    });
    assert!(rt.state.panes.computers.account.requests.is_empty());
    assert!(labelled(&rt, PAIR_AGAIN).is_none());
}

/// The same in a window as large as `size`.
fn pairing_window_in(
    size: (f32, f32),
    seen: &CallsSeen,
    state: &str,
    own: Option<&str>,
) -> Runtime<App> {
    let target = target_key().fingerprint();
    let mut rt = window_of(size);
    rt.update(|s, _| {
        readings_of(s, &target, state);
        s.computer_call = Some(seen.calls(answer));
        let mut account = Driver::for_test(joined(None));
        account.own = own.map(Into::into);
        account.targets_for_test(vec![PairingTarget {
            key: target_key(),
            name: NAME.into(),
            direct: vec![],
            relay: false,
        }]);
        s.panes.computers.account = account;
    });
    rt.window_focus(true);
    let pane = pane_id(&rt);
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        tx.focus(pane_key(pane), false);
    });
    settle(&mut rt, 4);
    rt
}

/// Draws frames until `shown` holds, at most twenty.
fn wait_until(rt: &mut Runtime<App>, what: &str, shown: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..20 {
        if shown(rt) {
            return;
        }
        rt.frame(1. / 60.);
    }
    panic!("{what} never showed");
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

fn opens(seen: &CallsSeen) -> Vec<serde_json::Value> {
    seen.0
        .borrow()
        .iter()
        .filter(|(op, ..)| *op == Op::CallosumRemotePairingOpen)
        .map(|(_, body, _)| {
            serde_json::from_slice::<serde_json::Value>(body).unwrap()["params"].clone()
        })
        .collect()
}

/// The two computers are paired and this app is in no account: the open row
/// says why nothing of that computer shows, and its button opens the account
/// card's own steps, which sends nothing.
#[test]
fn a_paired_computers_row_leads_an_app_outside_the_account_into_it() {
    let seen = CallsSeen::default();
    let mut rt = pairing_window(&seen, "paired", Some(APP));
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    settle(&mut rt, 2);
    let unpaired =
        format!("This app isn’t paired with {NAME}, so it can’t show its chats and approvals.");
    assert!(shows(&rt, &unpaired));
    let words = format!(
        "Alfonso on {HERE} isn’t in your account yet, so it can’t show {NAME}’s chats and \
         approvals."
    );
    let state = |rt: &mut Runtime<App>, state: RuntimeState| {
        rt.update(|s, _| {
            s.panes.computers.account = Driver::for_test(state);
        });
        settle(rt, 2);
    };
    state(&mut rt, RuntimeState::Starting);
    assert!(!shows(&rt, &words), "the account isn't read yet");
    state(&mut rt, RuntimeState::NotJoined { reason: None });
    assert!(shows(&rt, &words) && !shows(&rt, &unpaired));
    let sent = seen.ops().len();
    let button = rt.elements().into_iter().find(|e| {
        let key = e.key.as_deref().unwrap_or_default();
        !e.exiting && key.contains("-row-join-")
    });
    let button = button.expect("the row's button");
    assert_eq!(button.label.as_deref(), Some("Join your account"));
    click(&mut rt, button.rect);
    settle(&mut rt, 2);
    assert!(labelled(&rt, "Passkey").is_some(), "the ways to sign in");
    assert!(!shows(&rt, &words), "the card shows the joining");
    assert_eq!(seen.ops().len(), sent);
}

#[test]
fn pair_asks_this_computer_to_open_the_attempt_for_the_apps_own_key_and_logs_each_step() {
    let seen = CallsSeen::default();
    let mut rt = pairing_window(&seen, "paired", Some(APP));
    watch(
        &mut rt,
        &seen,
        vec![serde_json::to_vec(&json!({"state": "connecting", "attempt_id": ATTEMPT})).unwrap()],
        false,
    );
    let log = alfonso_core::log::capture(|| {
        hit(&mut rt, &format!("Pair with {NAME}"));
        wait_until(&mut rt, CONNECTING, |rt| shows(rt, CONNECTING));
    })
    .concat();
    assert_eq!(
        opens(&seen),
        [json!({"class": "app", "device": APP, "target": target_key().fingerprint()})]
    );
    assert_eq!(rt.state.panes.computers.account.requests, [Action::Pair]);
    for step in [
        format!("Pair pressed for {NAME}"),
        format!("asking this computer to open an attempt with {NAME}"),
        format!("CallosumRemotePairingOpen opened attempt {ATTEMPT}"),
        format!("attempt {ATTEMPT} is connecting"),
        format!("this app's side starts with {NAME}"),
    ] {
        assert!(log.contains(&step), "the log lacks {step:?}:\n{log}");
    }
    assert!(!log.contains(APP), "the log names this app's key:\n{log}");
}

/// The account can list a computer that it had removed and that has joined
/// again with the same key. The person reads that while the pairing runs, and
/// of no other computer.
#[test]
fn a_computer_that_joined_again_says_so_while_it_is_being_paired() {
    const AGAIN: &str = "Test workshop was removed from your account before, and has joined it \
                         again. Pair it only if you know about that.";
    for again in [true, false] {
        let seen = CallsSeen::default();
        let mut rt = pairing_window(&seen, "paired", Some(APP));
        if again {
            rt.update(|s, _| {
                let account = &mut s.panes.computers.account;
                account.joined_again_scene(target_key().fingerprint());
            });
        }
        watch(
            &mut rt,
            &seen,
            vec![
                serde_json::to_vec(&json!({"state": "connecting", "attempt_id": ATTEMPT})).unwrap(),
            ],
            false,
        );
        hit(&mut rt, &format!("Pair with {NAME}"));
        wait_until(&mut rt, CONNECTING, |rt| shows(rt, CONNECTING));
        assert_eq!(shows(&rt, AGAIN), again);
    }
}

/// Without the ask to this computer the app's side could only wait until
/// it ran out, showing "Connecting…" all along: so nothing starts, the place
/// names the computer that has to confirm, and the log says why.
#[test]
fn pair_starts_nothing_and_says_why_when_this_computer_cant_be_asked() {
    let words = cant_ask(HERE, NAME);
    for (case, why) in [
        ("no key for this app", "gave no key for this app"),
        (
            "an add flow open",
            "another attempt to add a device here is still open",
        ),
    ] {
        let seen = CallsSeen::default();
        let own = (!case.contains("no key")).then_some(APP);
        let mut rt = pairing_window(&seen, "paired", own);
        let log = alfonso_core::log::capture(|| {
            if case.contains("add flow") {
                press(&mut rt, Key::Down);
                press(&mut rt, Key::Right);
                hit(&mut rt, &format!("Add a phone or app to {NAME}"));
            }
            hit(&mut rt, &format!("Pair with {NAME}"));
            settle(&mut rt, 2);
        })
        .concat();
        assert!(opens(&seen).is_empty(), "{case}: an open was sent");
        assert!(
            rt.state.panes.computers.account.requests.is_empty(),
            "{case}: this app's side started with nobody to open the attempt"
        );
        assert!(shows(&rt, &words), "{case}: the reason isn't shown");
        assert!(!shows(&rt, CONNECTING), "{case}: Connecting… is shown");
        assert!(
            log.contains(why),
            "{case}: the log lacks the reason:\n{log}"
        );
        assert!(
            labelled(&rt, "Done").is_some(),
            "{case}: no way to put it away"
        );
    }
}

/// The account library's reason decides the words: running out of time or
/// not reaching the computer never reads as the computer saying no.
#[test]
fn an_attempt_that_ran_out_or_couldnt_connect_doesnt_read_as_a_refusal() {
    for (failure, words) in [
        (
            PairingFailure::Expired,
            "The pairing wasn’t confirmed in time. Nothing was paired.",
        ),
        (
            PairingFailure::Transport,
            "Test workshop couldn’t be reached. Nothing was paired.",
        ),
        (PairingFailure::PeerRefused, REFUSED),
    ] {
        let seen = CallsSeen::default();
        let mut rt = pairing_window(&seen, "paired", Some(APP));
        hit(&mut rt, &format!("Pair with {NAME}"));
        wait_until(&mut rt, CONNECTING, |rt| shows(rt, CONNECTING));
        let log = alfonso_core::log::capture(|| {
            rt.update(|s, _| {
                s.panes
                    .computers
                    .account
                    .record_state(joined(Some(PairingState::Finished(
                        PairingOutcome::NotGranted(NotGrantedReason::Ended(failure)),
                    ))))
            });
            wait_until(&mut rt, words, |rt| shows(rt, words));
        })
        .concat();
        if failure != PairingFailure::PeerRefused {
            assert!(!shows(&rt, REFUSED), "{failure:?} read as a refusal");
        }
        assert!(
            log.contains(&format!("{failure:?}")),
            "the log lacks the reason {failure:?}:\n{log}"
        );
    }
}

/// When this computer won't let the app be added, its own reason ends the
/// attempt at once, with the command that allows it, instead of the app's
/// side waiting until it runs out. Done puts it away; nothing is sent again.
#[test]
fn this_computers_refusal_ends_the_apps_attempt_with_the_command_that_allows_it() {
    let seen = CallsSeen::default();
    let mut rt = pairing_window(&seen, "paired", Some(APP));
    let failed = serde_json::to_vec(
        &json!({"state": "failed", "attempt_id": ATTEMPT, "reason": "fed_not_allowed"}),
    )
    .unwrap();
    watch(&mut rt, &seen, vec![failed], false);
    hit(&mut rt, &format!("Pair with {NAME}"));
    let command = "run ck callosum remote-pair allow";
    let has_command = |rt: &Runtime<App>| {
        rt.elements().iter().any(|element| {
            !element.exiting
                && element
                    .text
                    .as_deref()
                    .is_some_and(|text| text.contains(command))
        })
    };
    wait_until(&mut rt, command, has_command);
    assert!(!shows(&rt, CONNECTING));
    hit(&mut rt, "Done");
    assert!(rt.state.panes.computers.account.pairing.is_none());
    assert!(!has_command(&rt));
    wait(&mut rt, 1.0);
    assert_eq!(opens(&seen).len(), 1, "the open was sent again");
}
