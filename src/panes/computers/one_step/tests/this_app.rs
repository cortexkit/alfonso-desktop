//! This app's own card under the computer list: the press opens a batch with
//! a fresh one-use id, only an answer echoing it starts this app's side, and
//! the computers are named from this app's own copy of the account list.

use alfonso_core::panes::computers::one_step::Offered;
use alfonso_fed::batch::{
    BatchConsentTarget, BatchEnd, BatchOutcome, BatchProgress, BatchTarget, BatchTargetState,
    ConfirmerState, ExclusionReason, LowerHex, TargetCode,
};
use alfonso_fed::{PairingTarget, PublicKey, RuntimeState};

use super::*;
use crate::source::desktop_account::Driver;

const DEVICE_KEY: &str = "8080808080808080808080808080808080808080808080808080808080808080";

fn keys() -> [PublicKey; 3] {
    [1u8, 2, 3].map(|n| PublicKey::try_from_bytes([n; 32]).unwrap())
}

const NAMES: [&str; 3] = ["Test VM", "office-linux", "studio-pc"];

/// The open's answer, echoing `request_id`, offering all three computers
/// under names this computer made up.
fn local_reply(request_id: &str) -> Vec<u8> {
    bytes(&json!({
        "batch_id": BATCH,
        "capability": "ca".repeat(32),
        "confirmer_key": "61".repeat(32),
        "device": {"class": "app", "fingerprint": PHONE, "name": "Alfonso on mac-garden"},
        "request_id": request_id,
        "targets": keys().iter().map(|key| json!({
            "target_key": key.to_hex(),
            "name": "sent by Callosum",
            "short_fp": &key.fingerprint()[..8],
        })).collect::<Vec<_>>(),
    }))
}

/// A joined account listing the first `listed` computers, connected.
fn window(seen: &Seen, echo: bool, listed: usize) -> Runtime<App> {
    let mut rt = window_of((1220., 1100.));
    let answer = move |op: Op, params: &Value| -> Answer {
        Some(Ok(match op {
            Op::CallosumRemotePairingBatchOpen => local_reply(&if echo {
                params["request_id"].as_str().unwrap().to_owned()
            } else {
                "ab".repeat(16)
            }),
            _ => b"{}".to_vec(),
        }))
    };
    rt.update(|s, _| {
        crate::pane_alone(s, Component::Computers);
        let candidate = |key: &PublicKey, name: &str| Candidate {
            fingerprint: key.fingerprint(),
            name: name.into(),
            platform: "linux".into(),
            state: "paired".into(),
            online: None,
            last_seen_ms: None,
        };
        let keys = keys();
        s.data.computers.apply_read(Ok((
            Candidates {
                registry: "synced".into(),
                automatic_shares: None,
                devices: keys
                    .iter()
                    .zip(NAMES)
                    .map(|(k, n)| candidate(k, n))
                    .collect(),
            },
            vec![],
        )));
        s.data.computers.inventory = Some(Inventory {
            fingerprint: Some(HERE.into()),
            name: Some("mac-garden".into()),
            devices: keys
                .iter()
                .zip(NAMES)
                .map(|(k, n)| computer(&k.fingerprint(), n, "linux", "computer"))
                .collect(),
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        });
        let mut account = Driver::for_test(RuntimeState::Joined {
            device_list_revision: 1,
            pairing: None,
        });
        account.targets_for_test(
            keys.iter()
                .zip(NAMES)
                .take(listed)
                .map(|(key, name)| PairingTarget {
                    key: *key,
                    name: name.into(),
                    direct: vec![],
                    relay: true,
                })
                .collect(),
        );
        account.batch.device_key = Some(DEVICE_KEY.into());
        s.panes.computers.account = account;
        s.computer_call = Some(seen.calls(answer));
        s.computer_subscription = Some(seen.watches(
            vec![vec![bytes(&json!({
                "batch_id": BATCH,
                "device": {"class": "app", "fingerprint": PHONE, "name": "Alfonso on mac-garden"},
                "state": "confirming",
                "targets": keys.iter().map(|key| json!({
                    "fingerprint": key.fingerprint(),
                    "name": "sent by Callosum",
                    "target_key": key.to_hex(),
                    "state": "waiting",
                })).collect::<Vec<_>>(),
            }))]]
            .into(),
        ));
        s.panes.computers.one_step.offered = Offered {
            this_app: true,
            devices: false,
        };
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

fn target(
    index: usize,
    listed: bool,
    state: BatchTargetState,
    confirmer: ConfirmerState,
    code: Option<TargetCode>,
) -> BatchTarget {
    let key = keys()[index];
    BatchTarget {
        computer: BatchConsentTarget {
            target_key: LowerHex(*key.as_bytes()),
            name: listed.then(|| NAMES[index].into()),
            offered_name: (!listed).then(|| NAMES[index].into()),
            short_fingerprint: key.fingerprint()[..8].into(),
            excluded: (!listed).then_some(ExclusionReason::KeyDisagrees),
        },
        state,
        confirmer_state: confirmer,
        confirmer_code: code,
        attempt_ref: None,
    }
}

#[test]
fn this_apps_card_opens_with_a_fresh_id_and_names_computers_from_the_account() {
    let seen = Seen::default();
    let mut rt = window(&seen, true, 2);
    assert!(shows(
        &rt,
        "This app can’t open the chats on your other computers yet."
    ));
    letter(&mut rt, "p");
    assert_eq!(seen.ops()[0], Op::CallosumRemotePairingBatchOpen);
    let open = seen.params(0);
    assert_eq!(open["device_key"], DEVICE_KEY);
    let id = open["request_id"].as_str().unwrap();
    assert!(
        id.len() == 32
            && id
                .bytes()
                .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    // The answer echoed the press's id, so this app's side was asked for.
    assert_eq!(
        rt.state.panes.computers.account.batch.started_for_test(),
        Some(BATCH)
    );
    assert!(rt.state.panes.computers.account.batch.failed.is_none());
    assert!(shows(&rt, "Verify it\u{2019}s you on mac-garden"));
    assert!(shows(&rt, "Test VM"));
    assert!(!shows(&rt, "sent by Callosum"));
    // The third key isn't in this app's list: no name, only its key.
    assert!(shows(&rt, "Unknown computer"));

    let short = |index: usize| keys()[index].fingerprint()[..8].to_owned();
    rt.update(|s, _| {
        s.panes.computers.account.batch.report_for_test(
            BATCH,
            BatchProgress {
                batch_id: Some(LowerHex([0x42; 16])),
                targets: vec![
                    target(
                        0,
                        true,
                        BatchTargetState::Granted,
                        ConfirmerState::Granted,
                        None,
                    ),
                    target(
                        1,
                        true,
                        BatchTargetState::Skipped(TargetCode::NotAllowed),
                        ConfirmerState::Skipped,
                        Some(TargetCode::NotAllowed),
                    ),
                    target(
                        2,
                        false,
                        BatchTargetState::KeyDisagrees,
                        ConfirmerState::KeyDisagrees,
                        None,
                    ),
                ],
                end: Some(BatchEnd::Finished(BatchOutcome::Completed)),
            },
        );
    });
    settle(&mut rt, 3);
    assert!(shows(&rt, "Paired with 1 of 3 computers"));
    assert!(shows(
        &rt,
        "office-linux doesn’t let mac-garden add apps for it. On office-linux, turn on “Add \
         desktop apps” for mac-garden in Computers, then try again."
    ));
    // The left-out computer's name is only this computer's claim.
    assert!(shows(&rt, "Unknown computer"));
    let fp = format!("{} {}", &short(2)[..4], &short(2)[4..]);
    assert!(shows(
        &rt,
        &format!(
            "mac-garden offered “studio-pc” (key {fp}), but your account’s list doesn’t show \
             that key, so it was left out."
        )
    ));
    assert_eq!(seen.ops().len(), 2, "{:?}", seen.ops());
}

#[test]
fn an_answer_to_another_request_never_starts_this_apps_side() {
    let seen = Seen::default();
    let mut rt = window(&seen, false, 3);
    letter(&mut rt, "p");
    assert_eq!(seen.ops()[0], Op::CallosumRemotePairingBatchOpen);
    assert_eq!(
        rt.state.panes.computers.account.batch.failed.as_deref(),
        Some("Connected Devices answered another request.")
    );
    assert!(shows(&rt, "Connected Devices answered another request."));
}
