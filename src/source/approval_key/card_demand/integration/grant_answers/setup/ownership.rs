use alfonso_core::approval_registration::first_allow::{Switched, switch};
use alfonso_core::panes::approval_key::RowAction;
use std::sync::Mutex;
use subc_protocol::FrameType;
use subc_transport::read_frame;

use super::*;
use crate::source::{
    approval_key::owner::grant_setup::{GrantControl, capture_grant},
    settings_reads::shared::offline_transport,
};
use crate::state::WindowId;

mod first_allow;
mod input;
mod native;
mod painted_keys;
mod presses;
mod prompts;
mod recipients;
mod references;
mod rereads;

const REGISTER: &str = "callosum.local_approval_key_register";
const CONFIRM: &str = "callosum.approval_key_confirm";
const VAULT: &str = "secret.phone_keys_register";
const CHALLENGE: &str = "Register this computer for approvals? Enter PROCEED.";

#[derive(Default)]
struct Recorded {
    calls: Vec<(String, Value)>,
    fingerprint: Option<String>,
    /// Answers a paired confirmation as one whose reply was lost on its
    /// way back, so whether it applied stays unknown.
    lose_confirm: bool,
}

struct Daemon {
    _file: offline_transport::ConnectionFile,
    worker: tokio::task::JoinHandle<()>,
    record: Arc<Mutex<Recorded>>,
    challenge: Option<tokio::sync::oneshot::Sender<()>>,
    /// These tests are about "Set up approvals" as a press of its own.
    _apart: Switched,
}

impl Daemon {
    fn install(w: &mut Window, runtime: &tokio::runtime::Runtime) -> Self {
        let apart = switch(false);
        let (file, mut accepts) = offline_transport::listen(runtime);
        let record = Arc::new(Mutex::new(Recorded::default()));
        let calls = record.clone();
        let (challenge, release) = tokio::sync::oneshot::channel();
        let worker = runtime.spawn(async move {
            let mut release = Some(release);
            let mut stream = accepts.next().await;
            while let Ok(Some(frame)) = read_frame(&mut stream).await {
                if frame.header.ty != FrameType::Request {
                    continue;
                }
                let body: Value = serde_json::from_slice(&frame.body).unwrap();
                let op = body["op"].as_str().or_else(|| body["method"].as_str()).unwrap_or_default();
                let params = &body["params"];
                if !matches!(op, "route.open" | "server.describe") {
                    calls.lock().unwrap().calls.push((op.to_owned(), params.clone()));
                }
                let (kind, reply) = match op {
                    "route.open" if body["target"]["module_id"] == "callosum" => (
                        FrameType::Response,
                        json!({"op":"route.open","route_channel":9,"route_epoch":1}),
                    ),
                    "route.open" if body["target"]["module_id"] == "cingulate" => (
                        FrameType::Response,
                        json!({"op":"route.open","route_channel":10,"route_epoch":1}),
                    ),
                    CONFIRM if calls.lock().unwrap().lose_confirm => (
                        FrameType::Error,
                        json!({"code": "fed_outcome_unknown", "message": "the reply was lost"}),
                    ),
                    REGISTER | CONFIRM if release.is_some() => {
                        release.take().unwrap().await.unwrap();
                        (FrameType::Error, json!({
                            "code": "fed_operator_typed_confirmation_required", "message": "type confirmation",
                            "detail": {"confirm": "review-setup-token", "summary": CHALLENGE},
                        }))
                    }
                    LOCAL | REGISTER => {
                        let fingerprint = calls.lock().unwrap().fingerprint.clone();
                        (FrameType::Response, fingerprint.map_or(json!({"registered": false}), |fingerprint| {
                            json!({"registered": true, "registered_at_ms": 100, "fingerprint": fingerprint})
                        }))
                    }
                    CONFIRM => {
                        let key = calls.lock().unwrap().fingerprint.clone().expect("created key before Confirm");
                        (FrameType::Response, serde_json::from_slice(&positive(&key)).unwrap())
                    }
                    _ => (FrameType::Error, json!({"code":"not_served", "message":"outside the recorder"})),
                };
                offline_transport::answer(&mut stream, &frame, kind, frame.header.corr, reply).await;
            }
        });
        let consumer = file.connect(runtime);
        w.rt.update(|s, _| {
            let live = Live::for_avatar_benchmark(Arc::new(|| {}));
            assert!(live.consumer.set(consumer.clone()).is_ok());
            s.data.computers.inventory = Some(alfonso_core::wire::computers::Inventory {
                fingerprint: Some(HERE.into()),
                name: None,
                devices: vec![],
                unpaired_hub: None,
                local_network_refused: false,
                ..alfonso_core::wire::computers::Inventory::default()
            });
            *s.live = Some(live);
            report(s, consumer.current_epoch());
        });
        Self {
            _file: file,
            worker,
            record,
            challenge: Some(challenge),
            _apart: apart,
        }
    }

    fn calls(&self) -> Vec<String> {
        self.record
            .lock()
            .unwrap()
            .calls
            .iter()
            // Opening a paired computer also starts ordinary inventory
            // reads. Keep registration and any unexpected answer in order.
            .filter(|(op, _)| matches!(op.as_str(), LOCAL | REGISTER | CONFIRM | VAULT | ANSWER))
            .map(|(op, _)| op.clone())
            .collect()
    }

    fn release(&mut self) {
        self.challenge.take().unwrap().send(()).unwrap();
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.worker.abort();
    }
}

fn control(s: &App, which: WindowId, action: Option<RowAction>) -> Option<GrantControl> {
    let Some(crate::dialog::Dialog::Ask(opened)) = Shown::peek(&s.windows.get(which).dialog) else {
        return None;
    };
    let binding = keys(s)
        .grant_drawn(s.windows.number(which), opened.serial())?
        .setup_binding?;
    capture_grant(s, which, binding, action)
}

/// The control the review's footer painted for `action` (none for Cancel)
/// in the first window, once a frame painted it.
fn first_control(w: &mut Window, action: Option<RowAction>) -> GrantControl {
    w.until("the review’s footer painted the control", |s| {
        input::button_key(s, action).is_some()
    });
    control(w.state(), w.state().windows.first_id(), action).expect("control on this exact review")
}

fn press_setup(w: &mut Window, action: Option<RowAction>) {
    settle_gate(w);
    w.until("the review’s footer painted the control", |s| {
        input::button_key(s, action).is_some()
    });
    let key = input::button_key(w.state(), action).expect("painted setup action");
    press(w, &key);
}

fn reset_store(w: &mut Window, missing: bool) -> (MemoryStore, store::Opener) {
    let memory = MemoryStore::default();
    let stored = memory.open(KeyForm::P256, GuardKind::BiometryOrPassword);
    if !missing {
        stored.make_approval_if_absent(&store::slot()).unwrap();
    }
    stored.make_deposit_if_absent(&store::slot()).unwrap();
    let opener =
        store::Opener::Memory(memory.clone(), KeyForm::P256, GuardKind::BiometryOrPassword);
    w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        keys.store = store::Store::default();
        keys.opener = opener.clone();
        keys.test_look();
    });
    (memory, opener)
}

fn fingerprint(opener: &store::Opener) -> String {
    let (keys, _) = store::look(&store::Store::default(), opener);
    let Slot::Found(key) = keys.approval else {
        panic!("expected a stored approval key");
    };
    hex::encode(key.fingerprint())
}

fn waiting(s: &App) -> bool {
    matches!(setup(s), Some(Setup::Typed(typed)) if typed.words == CHALLENGE)
}

fn paired_off(w: &mut Window, recorder: &Arc<Recorder>) {
    recorder.reply(PAIRED, off());
    recorder.reply(VAULT, br#"{"status":"stored"}"#.to_vec());
    w.rt.update(|s, _| links(s, recorder, None));
    w.until("ordinary paired registration status", |s| settled(s, A));
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("Off on the exact paired filing route", |s| {
        offer(s) == Some((GrantSetupAction::Paired, A.into()))
    });
}

fn local_off(w: &mut Window) {
    w.list(None, &[ID]);
    w.open(ID);
    w.until("Off on the local filing route", |s| {
        offer(s) == Some((GrantSetupAction::Local, HERE.into()))
    });
}

fn allow(s: &App) -> bool {
    drawn(s).is_some_and(|d| d.allow.is_some())
}

#[test]
fn local_grant_setup_creates_its_missing_key_then_registers_and_reads_once() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, true);
    let mut daemon = Daemon::install(&mut w, &runtime);
    local_off(&mut w);
    let status_before = daemon.calls();
    assert!(!status_before.is_empty() && status_before.iter().all(|op| op == LOCAL));
    let serial = opened_serial(w.state());
    let _ = crate::gate::take_authorized();
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("the first local registration", |_| {
        daemon.calls().last().is_some_and(|op| op == REGISTER)
    });
    let key = fingerprint(&opener);
    assert!(!allow(w.state()));
    daemon.release();
    w.until("the local challenge", waiting);
    daemon.record.lock().unwrap().fingerprint = Some(key);
    press_setup(&mut w, Some(RowAction::Confirm));
    w.until("fresh Allow in the same local review", allow);
    assert_eq!(opened_serial(w.state()), serial);
    idle(&mut w);
    assert_eq!(
        daemon.calls(),
        [
            status_before,
            vec![REGISTER.into(), REGISTER.into(), LOCAL.into()]
        ]
        .concat()
    );
    assert_eq!(crate::gate::take_authorized().len(), 2);
    assert_eq!(
        daemon
            .record
            .lock()
            .unwrap()
            .calls
            .iter()
            .filter(|(op, _)| op == REGISTER)
            .nth(1)
            .unwrap()
            .1["confirm"],
        "review-setup-token"
    );
}

#[test]
fn paired_grant_setup_creates_its_missing_key_and_reveals_only_its_own_challenge() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, true);
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    let before_reads = reads(&there);
    let serial = opened_serial(w.state());
    super::super::assisted::checking(&mut w, None);
    let stale_setup = first_control(&mut w, Some(RowAction::SetUp));
    let _ = crate::gate::take_authorized();
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("the first paired confirmation request", |_| {
        daemon.calls().contains(&CONFIRM.into())
    });
    w.cover();
    w.open_other(ID);
    daemon.release();
    w.until("a challenge under the cover", |s| {
        keys(s).registration.confirmation_summary(A).is_some()
    });
    let other = w.state().windows.id_of(Some("second-review-window"));
    assert!(control(w.state(), other, Some(RowAction::Confirm)).is_none());
    assert!(control(w.state(), other, None).is_none());
    w.close();
    w.until("reveal to the initiating review", waiting);
    let stale_confirm = first_control(&mut w, Some(RowAction::Confirm));
    w.cover();
    w.rt.update(|s, tx| stale_confirm.press(s, tx));
    w.close();
    w.until("challenge still waiting after the second reveal", waiting);
    settle_gate(&mut w);
    w.rt.update(|s, tx| {
        stale_confirm.press(s, tx);
        stale_setup.press(s, tx);
    });
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert!(super::super::assisted::recorder(&w).asks.is_empty());
    let key = fingerprint(&opener);
    there.replace_reply_when(PAIRED, json!({}), &positive(&key));
    daemon.record.lock().unwrap().fingerprint = Some(key.clone());
    let signer = prompt(&mut w);
    press_setup(&mut w, Some(RowAction::Confirm));
    w.until("fresh Allow after paired vault and status", allow);
    assert_eq!(opened_serial(w.state()), serial);
    assert_eq!(writes(&there), [VAULT]);
    assert_eq!(reads(&there), before_reads + 1);
    let local: Vec<_> = daemon
        .calls()
        .into_iter()
        .filter(|op| op != LOCAL)
        .collect();
    assert_eq!(local, [CONFIRM, CONFIRM]);
    let steps: Vec<_> = there
        .asked()
        .into_iter()
        .filter(|call| matches!(call.method.as_str(), VAULT | PAIRED))
        .skip(before_reads)
        .map(|call| call.method)
        .collect();
    assert_eq!(steps, [VAULT, PAIRED]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    assert_eq!(signer.asked(), 0, "setup did not ask to sign the grant");
    assert!(answers(&there).is_empty());

    there.reply_when(ANSWER, json!({}), approved_here());
    press(&mut w, "permission-answer-1");
    w.until("a separate Allow asks for the signature", |_| {
        signer.asked() == 1
    });
    assert!(answers(&there).is_empty());
    signer.answer(CheckOutcome::Approved);
    w.until("the current filing was answered", |s| opened_serial(s) == 0);
    assert_eq!(writes(&there), [VAULT, ANSWER]);
    let answers = answers(&there);
    assert_eq!(answers.len(), 1);
    assert_eq!(answers[0]["elicitationId"], ID);
    assert_eq!(answers[0]["choiceId"], "approve");
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn grant_setup_again_uses_the_same_key_and_reads_without_writing_the_vault() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let (_, opener) = reset_store(&mut w, false);
    let key = fingerprint(&opener);
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    there.reply(PAIRED, lost(&key));
    w.rt.update(|s, _| links(s, &there, None));
    w.until("ordinary paired registration status", |s| settled(s, A));
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("same-key Lost", |s| {
        offer(s) == Some((GrantSetupAction::Again, A.into()))
    });
    let reads_before = reads(&there);
    let _ = crate::gate::take_authorized();
    press_setup(&mut w, Some(RowAction::SetUpAgain));
    w.until("re-vouch reaches Connected Devices", |_| {
        daemon.calls().contains(&CONFIRM.into())
    });
    daemon.release();
    w.until("re-vouch challenge", waiting);
    daemon.record.lock().unwrap().fingerprint = Some(key.clone());
    there.replace_reply_when(PAIRED, json!({}), &positive(&key));
    press_setup(&mut w, Some(RowAction::Confirm));
    w.until("re-vouch status proves Allow", allow);
    idle(&mut w);
    assert_eq!(fingerprint(&opener), key);
    assert_eq!(
        daemon
            .calls()
            .into_iter()
            .filter(|op| op != LOCAL)
            .collect::<Vec<_>>(),
        [CONFIRM, CONFIRM]
    );
    assert_eq!(writes(&there), Vec::<String>::new());
    assert_eq!(reads(&there), reads_before + 1);
    assert_eq!(crate::gate::take_authorized().len(), 2);
}

#[test]
fn grant_setup_does_not_register_an_external_key_that_appears_while_waiting() {
    for paired in [false, true] {
        let runtime = daemon_runtime();
        let mut w = input::window();
        let (memory, opener) = reset_store(&mut w, true);
        let daemon = Daemon::install(&mut w, &runtime);
        let there = recorder();
        if paired {
            paired_off(&mut w, &there);
        } else {
            local_off(&mut w);
        }
        let changes = keys(w.state()).changes.clone();
        let turn = changes.take();
        let _ = crate::gate::take_authorized();
        press_setup(&mut w, Some(RowAction::SetUp));
        w.until("key creation is queued", |s| {
            setup(s) == Some(Setup::SettingUp)
        });
        memory
            .open(KeyForm::P256, GuardKind::BiometryOrPassword)
            .make_approval_if_absent(&store::slot())
            .unwrap();
        let external = fingerprint(&opener);
        drop(turn);
        w.until("external key observed without continuing setup", |s| {
            keys(s).approval_fingerprint.as_deref() == Some(external.as_str())
                && (setup(s) != Some(Setup::SettingUp)
                    || daemon
                        .calls()
                        .iter()
                        .any(|op| matches!(op.as_str(), REGISTER | CONFIRM)))
        });
        idle(&mut w);
        assert!(
            daemon.calls().iter().all(|op| op == LOCAL),
            "an Existing key cannot authorize registration"
        );
        assert!(writes(&there).is_empty());
        assert_eq!(fingerprint(&opener), external, "no repair or deletion");
        assert_eq!(crate::gate::take_authorized().len(), 1);
    }
}

#[test]
fn grant_setup_owner_does_not_move_to_a_reopened_review_or_other_window() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    reset_store(&mut w, false);
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    let serial = opened_serial(w.state());
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("initial confirmation call handed off", |_| {
        daemon.calls().contains(&CONFIRM.into())
    });
    w.open_other(ID);
    w.close();
    w.open(ID);
    assert_ne!(opened_serial(w.state()), serial);
    daemon.release();
    w.until("retired owner cannot retain the challenge", |s| {
        !keys(s).rules_write_pending(A)
    });
    idle(&mut w);
    let other = w.state().windows.id_of(Some("second-review-window"));
    for which in [w.state().windows.first_id(), other] {
        assert!(control(w.state(), which, Some(RowAction::Confirm)).is_none());
        assert!(control(w.state(), which, None).is_none());
    }
    assert_eq!(keys(w.state()).registration.confirmation_summary(A), None);
    assert_eq!(
        daemon
            .calls()
            .into_iter()
            .filter(|op| op != LOCAL)
            .collect::<Vec<_>>(),
        [CONFIRM]
    );
    assert!(writes(&there).is_empty());
}

#[test]
fn grant_setup_menu_and_timeout_do_not_admit_a_captured_confirmation() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let mut daemon = Daemon::install(&mut w, &runtime);
    local_off(&mut w);
    let _ = crate::gate::take_authorized();
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("local registration requested", |_| {
        daemon.calls().contains(&REGISTER.into())
    });
    daemon.release();
    w.until("typed confirmation waits", waiting);
    let confirm = first_control(&mut w, Some(RowAction::Confirm));
    let cancel = first_control(&mut w, None);
    settle_gate(&mut w);
    w.rt.update(|s, tx| {
        *s.windows.first_mut().menu = Some(crate::menu::Opened::new(
            "permission-body".into(),
            "Options",
            Vec::new(),
        ));
        confirm.press(s, tx);
        cancel.press(s, tx);
        assert!(keys(s).registration.local_confirmation().is_some());
        *s.windows.first_mut().menu = None;
        confirm.press(s, tx);
        assert!(keys(s).registration.local_confirmation().is_some());
    });
    w.until("the same challenge with freshly drawn controls", waiting);
    let expired = first_control(&mut w, Some(RowAction::Confirm));
    w.rt.update(|s, tx| {
        s.data
            .approval_keys
            .expire_setup_challenges(Instant::now() + Duration::from_secs(121));
        expired.press(s, tx);
    });
    idle(&mut w);
    assert!(!waiting(w.state()));
    assert_eq!(
        daemon.calls().iter().filter(|op| *op == REGISTER).count(),
        1
    );
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn grant_setup_check_again_is_one_bound_status_read_and_never_an_answer() {
    let mut w = input::window();
    let there = paired(&w.approval);
    w.rt.update(|s, _| links(s, &there, None));
    w.until("ordinary paired status", |s| settled(s, A));
    there.replace_with_refusal(PAIRED, json!({}), REFUSAL);
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("a supported registration recheck", |s| {
        matches!(setup(s), Some(Setup::CheckAgain(_)))
    });
    let check = first_control(&mut w, Some(RowAction::CheckAgain));
    let before = reads(&there);
    let _ = crate::gate::take_authorized();
    w.rt.update(|s, tx| {
        *s.windows.first_mut().menu = Some(crate::menu::Opened::new(
            "permission-body".into(),
            "Options",
            Vec::new(),
        ));
        check.press(s, tx);
        *s.windows.first_mut().menu = None;
        check.press(s, tx);
    });
    idle(&mut w);
    assert_eq!(reads(&there), before);
    there.replace_reply_when(PAIRED, json!({}), &positive(&w.approval));
    press_setup(&mut w, Some(RowAction::CheckAgain));
    w.until("fresh matching status after explicit Check again", allow);
    assert_eq!(reads(&there), before + 1);
    assert!(writes(&there).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn admitting_a_decline_retires_setup_even_if_the_answer_was_not_sent() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let mut daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    let _ = crate::gate::take_authorized();
    press_setup(&mut w, Some(RowAction::SetUp));
    w.until("setup’s first write is waiting", |_| {
        daemon.calls().contains(&CONFIRM.into())
    });
    there.answer_when(
        ANSWER,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    settle_gate(&mut w);
    press(&mut w, "permission-answer-2");
    w.until("an explicit NotSent from the grant driver", |s| {
        drawn(s).is_some_and(|d| d.status == Some(Status::NotSent))
    });
    daemon.release();
    w.until("old setup no longer pending", |s| {
        !keys(s).rules_write_pending(A)
    });
    idle(&mut w);
    assert_eq!(
        setup(w.state()),
        None,
        "the answer recovery note owns the footer"
    );
    assert_eq!(keys(w.state()).registration.confirmation_summary(A), None);
    assert_eq!(writes(&there), [ANSWER]);
    assert_eq!(
        daemon
            .calls()
            .into_iter()
            .filter(|op| op != LOCAL)
            .collect::<Vec<_>>(),
        [CONFIRM]
    );
    assert_eq!(crate::gate::take_authorized().len(), 2);
}
