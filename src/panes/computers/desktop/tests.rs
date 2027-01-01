use alfonso_core::gate::Gate;
use alfonso_fed::RuntimeState;
use rune::Runtime;

use super::*;
use crate::screen_tests::{click, labelled, top_of, window_of};
use crate::source::desktop_account::Driver;

const CODE: &str = "WDJB-MJHT";
const PAGE: &str = "https://example.test/device";
const PRIMARY: &str = "Copy code and open GitHub";
const REOPEN: &str = "Open GitHub’s page again";

#[test]
fn permissions_only_names_computers_the_joined_app_can_pair_with() {
    use alfonso_core::wire::computers::{Candidates, Device, Inventory};
    use alfonso_fed::{PairingTarget, PublicKey};

    let mut rt = window_of((1200., 900.));
    rt.update(|s, _| {
        let key = PublicKey::try_from_bytes([1; 32]).unwrap();
        let id = key.fingerprint();
        let candidate = Candidate {
            fingerprint: id.clone(),
            name: "Garden shed".into(),
            platform: "linux".into(),
            state: "paired".into(),
            online: Some(true),
            last_seen_ms: None,
        };
        let list = |candidate: Candidate| Candidates {
            registry: "synced".into(),
            devices: vec![candidate],
            automatic_shares: None,
        };
        let peer = Device {
            fingerprint: id.clone(),
            class: "computer".into(),
            trust: Some("verified".into()),
            tunnel: "established".into(),
            ..Device::default()
        };
        s.data.computers.read = Some(Ok(list(candidate.clone())));
        s.data.computers.inventory = Some(Inventory {
            devices: vec![peer.clone()],
            ..Inventory::default()
        });
        let account = |state| {
            let mut account = Driver::for_test(state);
            account.targets_for_test(vec![PairingTarget {
                key,
                name: candidate.name.clone(),
                direct: vec![],
                relay: true,
            }]);
            account
        };
        s.panes.computers.account = account(RuntimeState::NotJoined { reason: None });
        assert!(pairable_in_account(s).is_empty(), "the app has not joined");
        s.panes.computers.account = account(RuntimeState::Joined {
            device_list_revision: 1,
            pairing: None,
        });
        assert_eq!(pairable_in_account(s), [&candidate]);

        s.data.computers.read = None;
        assert!(pairable_in_account(s).is_empty(), "candidate read pending");
        s.data.computers.read = Some(Err("could not read computers".into()));
        assert!(pairable_in_account(s).is_empty(), "candidate read failed");
        s.data.computers.read = Some(Ok(list(candidate.clone())));
        s.data.computers.inventory = None;
        assert!(pairable_in_account(s).is_empty(), "devices read pending");
        s.data.computers.inventory = Some(Inventory::default());
        assert!(pairable_in_account(s).is_empty(), "an account entry alone");
        s.data
            .computers
            .inventory
            .as_mut()
            .unwrap()
            .devices
            .push(peer);
        for state in ["available", "unavailable"] {
            s.data.computers.read = Some(Ok(list(Candidate {
                state: state.into(),
                ..candidate.clone()
            })));
            assert!(pairable_in_account(s).is_empty(), "candidate is {state}");
        }
        s.data.computers.read = Some(Ok(list(candidate)));
        s.data.computers.inventory.as_mut().unwrap().devices[0].tunnel =
            "closed:fed_suspended".into();
        assert!(pairable_in_account(s).is_empty(), "removed computer");
        s.data.computers.inventory.as_mut().unwrap().devices[0].tunnel =
            "closed:not_running".into();
        assert!(pairable_in_account(s).is_empty(), "unconnected computer");
        s.panes.computers.account.paired_for_test(vec![id]);
        assert!(
            pairable_in_account(s).is_empty(),
            "offline and already paired"
        );
        s.data.computers.inventory.as_mut().unwrap().devices[0].tunnel = "established".into();
        assert!(
            pairable_in_account(s).is_empty(),
            "online and already paired"
        );
    });
}

fn press(rt: &mut Runtime<App>, label: &str) {
    let button = labelled(rt, label).unwrap_or_else(|| panic!("missing {label} button"));
    click(rt, button);
}

fn wait_for(rt: &mut Runtime<App>, label: &str) {
    wait_until(rt, label, |rt| labelled(rt, label).is_some());
}

fn wait_until(rt: &mut Runtime<App>, words: &str, visible: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..10 {
        if visible(rt) {
            return;
        }
        rt.frame(0.);
    }
    panic!("missing {words} after ten frames");
}

fn code_panel(page: &str) -> Runtime<App> {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.panes.computers.account = Driver::for_test(RuntimeState::NotJoined { reason: None });
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    wait_for(&mut rt, "Join your account");
    press(&mut rt, "Join your account");
    wait_for(&mut rt, "GitHub");
    press(&mut rt, "GitHub");
    rt.update(|s, _| {
        s.panes
            .computers
            .account
            .record_device_reply(rules::Way::GitHub, CODE, page)
    });
    wait_for(&mut rt, PRIMARY);
    rt
}

const ACCOUNT: &str = "01K00000000000000000000AA1";

#[test]
fn companion_waiting_for_continue_leaves_the_ordinary_sign_in_control() {
    const WORDS: &str = "Press Continue in Alfonso Setup to finish adding this computer.";
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        let mut account = Driver::for_test(RuntimeState::NotJoined { reason: None });
        account.show_companion_continue_for_test(ACCOUNT);
        s.panes.computers.account = account;
    });
    wait_until(&mut rt, WORDS, |rt| top_of(rt, WORDS).is_some());
    let sign_in = labelled(&rt, "Join your account").expect("ordinary sign-in control");
    assert!(top_of(&rt, WORDS).unwrap() < sign_in[1]);
    assert_eq!(
        rt.elements()
            .iter()
            .filter(|e| e.role == "status" && e.label.as_deref() == Some(WORDS) && !e.exiting)
            .count(),
        1
    );
    assert!(labelled(&rt, crate::dialog::setup::CONTINUE_ADDED).is_none());
}

#[test]
fn companion_continue_opens_the_approval_without_authorizing_it() {
    use std::sync::mpsc::channel;

    use crate::source::setup::enrollment::resume;

    let mut rt = window_of((1200., 1100.));
    let (status, status_in) = channel();
    let (review, review_in) = channel();
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.set_run(crate::instance::Run::classify(
            false, false, false, false, false,
        ));
        s.panes.computers.account = Driver::for_test(RuntimeState::NotJoined { reason: None });
        Driver::read_companion_continue_for_test(&mut s.data);
        s.setup_run.enrollment.resume.status_script = Some(status_in);
        s.setup_run.enrollment.resume.review_script = Some(review_in);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    let added = include_bytes!(
        "../../../../fixtures/login-pair-new-computer-v1.1-pretag/status-before-continue.jsonl"
    );
    status.send(resume::recorded((0, added), None)).unwrap();
    let button = crate::dialog::setup::CONTINUE_ADDED;
    wait_for(&mut rt, button);
    assert!(top_of(&rt, "Press Continue in Alfonso Setup").is_none());
    assert!(labelled(&rt, "Join your account").is_some());
    assert!(top_of(&rt, "This computer is in your account now. Continue to connect it with your other computers.").is_some());
    let root = &rt.state.view_of(crate::state::FIRST).root;
    let pane = root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == alfonso_core::views::Component::Computers)
        .map(|(pane, _)| pane)
        .expect("the page is open");
    assert!(
        super::controls(&rt.state, pane).contains(&super::continue_key(pane)),
        "Tab reaches the button"
    );
    crate::gate::take_authorized();
    press(&mut rt, button);
    review.send(resume::recorded((0, added), Some((0, include_bytes!(
        "../../../../fixtures/login-pair-new-computer-v1/setup-closed-before-continue-then-called-again.jsonl"
    ))))).unwrap();
    wait_until(&mut rt, "This computer is added", |rt| {
        top_of(rt, "This computer is added").is_some()
    });
    assert!(labelled(&rt, "Continue").is_some());
    assert!(rt.state.setup_run.enrollment.started.is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}

fn waiting_request(activate_after_ms: Option<i64>) -> RuntimeState {
    RuntimeState::Pending(alfonso_fed::PendingApproval {
        account_id: ACCOUNT.into(),
        enrollment_id: "01ARZ3NDEKTSV4RRFFQ69G5FAW".into(),
        fingerprint: "ab".repeat(32),
        code: Some("418207963551".into()),
        activate_after_ms,
        expires_at: None,
        next_poll_at: None,
    })
}

#[test]
fn computers_waiting_card_shows_the_latest_join_date_below_the_code() {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        let now = 1_798_500_000_000;
        s.clock.pin_sample_at(now);
        s.model.now = now;
        s.panes.computers.account = Driver::for_test(waiting_request(Some(1_798_741_020_000)));
    });
    let words = |day: u8| {
        format!(
            "If nobody answers, this app joins by itself on {day} Dec at 18:17. If you cancel, this device can ask again only after 24 hours."
        )
    };
    let later = words(31);
    wait_until(&mut rt, &later, |rt| top_of(rt, &later).is_some());
    let code = top_of(&rt, "418 207 963 551").expect("waiting code");
    let deadline = top_of(&rt, &later).unwrap();
    let cancel = labelled(&rt, "Cancel the request").expect("cancel control")[1];
    assert!(code < deadline && deadline < cancel);

    rt.update(|s, _| {
        s.panes
            .computers
            .account
            .record_state(waiting_request(Some(1_798_654_620_000)))
    });
    let earlier = words(30);
    wait_until(&mut rt, &earlier, |rt| top_of(rt, &earlier).is_some());
    assert!(top_of(&rt, &later).is_none());
}

#[test]
fn computers_waiting_card_offers_the_terminal_only_for_the_same_account() {
    const INSTRUCTIONS: &str = "Approve this app on your phone, or on a computer in your account, by typing this code there.";
    const COMMAND: &str = "ck account devices list";
    let mut rt = window_of((1200., 1100.));
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.panes.computers.account = Driver::for_test(waiting_request(None));
    });
    let hint = format!(
        "{INSTRUCTIONS} This computer is in your account too, so you can do it in a terminal here:"
    );
    for (account, shown) in [
        (Some(ACCOUNT), true),
        (Some("other-account"), false),
        (None, false),
    ] {
        rt.update(|s, _| {
            s.panes.computers.add_here = crate::source::account_login::Driver::pictured(
                account.map(|id| Standing::In(id.into())),
                None,
            );
        });
        let instructions = if shown { &hint } else { INSTRUCTIONS };
        wait_until(&mut rt, instructions, |rt| {
            top_of(rt, instructions).is_some()
        });
        assert_eq!(top_of(&rt, COMMAND).is_some(), shown);
        let copy = rt.elements().into_iter().find(|element| {
            !element.exiting
                && element
                    .key
                    .as_deref()
                    .is_some_and(|key| key.ends_with("-copy-account-devices"))
        });
        if shown {
            assert!(top_of(&rt, instructions) < top_of(&rt, COMMAND));
            let copy = copy.expect("the command offers Copy");
            assert!(copy.focusable);
            assert_eq!(copy.label.as_deref(), Some("Copy command"));
            click(&mut rt, copy.rect);
            assert_eq!(clipboard.content().unwrap().text(), COMMAND);
        } else {
            assert!(copy.is_none());
        }
    }
}

#[test]
fn join_cooldown_counts_down_and_reenables_try_again() {
    const MINUTE: i64 = 60_000;
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.clock.pin_sample_at(s.model.now);
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(s.model.now)));
        let mut account = Driver::for_test(RuntimeState::NotJoined { reason: None });
        account.record_join_wait(std::time::Duration::from_secs(12 * 60));
        s.panes.computers.account = account;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    wait_until(&mut rt, "12-minute wait", |rt| {
        top_of(rt, "Try again in 12 minutes.").is_some()
    });
    let disabled = rt
        .elements()
        .into_iter()
        .find(|element| element.label.as_deref() == Some("Try again") && !element.exiting)
        .expect("the disabled button is still named");
    assert!(!disabled.focusable);
    click(&mut rt, disabled.rect);
    assert!(labelled(&rt, "GitHub").is_none());

    let start = rt.state.model.now;
    let advance = |rt: &mut Runtime<App>, time| {
        rt.update(move |s, _| {
            s.test_clock.as_ref().unwrap().set(time);
            s.model.now = time;
        });
    };
    advance(&mut rt, start + 11 * MINUTE);
    wait_until(&mut rt, "1-minute wait", |rt| {
        top_of(rt, "Try again in 1 minute.").is_some()
    });
    advance(&mut rt, start + 12 * MINUTE);
    wait_until(&mut rt, "wait to end", |rt| {
        top_of(rt, "Try again in 1 minute.").is_none()
    });
    assert!(
        labelled(&rt, "GitHub").is_none(),
        "nothing retries on its own"
    );
    press(&mut rt, "Try again");
    wait_for(&mut rt, "GitHub");
}

#[test]
fn first_hello_names_a_computer_in_the_open_window() {
    use alfonso_core::wire::computers::{Device, DeviceEvent, Inventory};
    use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};

    use crate::{
        shown::ShownBy,
        source::{Live, moved_away::BIRCH},
    };

    let fixture: serde_json::Value = serde_json::from_str(include_str!(
        "../../../../fixtures/agent-identity-reads-v1/fleet-identity.json"
    ))
    .unwrap();
    let reply: AgentFleetIdentityReply =
        serde_json::from_value(fixture[0]["reply"]["result"].clone()).unwrap();
    let Presence::Present(agents) = reply.agents else {
        panic!("a sample fleet")
    };
    let agent = agents[0].agent_id.clone();
    let away = agent.clone();
    let pairing = |box_id: Option<&str>| {
        vec![alfonso_fed::PairedComputer {
            fingerprint: BIRCH[1].into(),
            box_id: box_id.map(str::to_owned),
        }]
    };

    let mut rt = window_of((1440., 900.));
    rt.update(move |s, _| {
        crate::live_computers_scene(s);
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(s.model.now)));
        s.data
            .computers
            .apply_devices(DeviceEvent::Snapshot(Inventory {
                name: Some("Willow".into()),
                devices: vec![Device {
                    fingerprint: BIRCH[1].into(),
                    name: Some(BIRCH[2].into()),
                    class: "computer".into(),
                    ..Device::default()
                }],
                ..Inventory::default()
            }));
        let live = Live::for_avatar_benchmark(std::sync::Arc::new(|| {}));
        live.queue_for_test(move |data| {
            data.fleet.replace(agents);
            data.scene_on_birch(&away);
        });
        *s.live = Some(live);
        let mut account = Driver::for_test(RuntimeState::Joined {
            pairing: None,
            device_list_revision: 1,
        });
        account.queue_inventory_for_test(pairing(None));
        s.panes.computers.account = account;
    });
    let place = |rt: &Runtime<App>| rt.state.agent(&agent).and_then(|a| a.place.clone());
    wait_until(&mut rt, "the Fonso's place", |rt| {
        place(rt).is_some_and(|place| place.holder_box.as_deref() == Some(BIRCH[0]))
    });
    assert_eq!(place(&rt).unwrap().holder_name, None);
    let bindings = ShownBy::stamp(&rt.state.data.bindings);

    let report_machine = |rt: &mut Runtime<App>| {
        rt.update(move |s, _| {
            s.panes
                .computers
                .account
                .queue_inventory_for_test(pairing(Some(BIRCH[0])));
        });
        rt.frame(0.);
    };
    report_machine(&mut rt);
    assert_eq!(place(&rt).unwrap().holder_name.as_deref(), Some(BIRCH[2]));
    assert_eq!(ShownBy::stamp(&rt.state.data.bindings), bindings);

    let model = ShownBy::stamp(&rt.state.model);
    report_machine(&mut rt);
    assert_eq!(
        ShownBy::stamp(&rt.state.model),
        model,
        "an identical map does not replace the model"
    );
}

#[test]
fn sign_in_github_shows_the_code_without_opening_a_page() {
    let mut rt = code_panel(PAGE);
    assert!(top_of(&rt, CODE).is_some());
    assert!(top_of(&rt, "Copy this code, then enter it on GitHub’s page.").is_some());
    assert!(top_of(&rt, "Waiting for you to finish in the browser…").is_none());
    assert_eq!(
        rt.take_url_requests(),
        Vec::<String>::new(),
        "showing the device code must not request the browser before a second press"
    );
}

#[test]
fn sign_in_primary_copies_before_requesting_the_browser() {
    let mut rt = code_panel(PAGE);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);

    press(&mut rt, PRIMARY);
    assert_eq!(clipboard.content().unwrap().text(), CODE);
    assert!(
        rt.take_url_requests().is_empty(),
        "the browser was requested before the clipboard reply"
    );
    wait_for(&mut rt, REOPEN);
    assert_eq!(rt.take_url_requests(), [PAGE]);
    assert!(top_of(&rt, "Waiting for you to finish in the browser…").is_some());

    press(&mut rt, REOPEN);
    assert_eq!(rt.take_url_requests(), [PAGE]);
    assert_eq!(clipboard.revision(), 1, "reopening does not copy again");
}

#[test]
fn sign_in_copy_acknowledgement_expires_after_two_scene_seconds() {
    let mut rt = code_panel(PAGE);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, "Copy code");
    wait_for(&mut rt, "Copied");
    assert_eq!(clipboard.content().unwrap().text(), CODE);
    assert!(rt.take_url_requests().is_empty());

    rt.frame(1.999);
    assert!(labelled(&rt, "Copied").is_some());
    rt.frame(0.002);
    assert!(labelled(&rt, "Copied").is_none());
    assert!(labelled(&rt, "Copy code").is_some());
}

#[test]
fn sign_in_copy_and_open_cannot_act_in_a_look_only_window() {
    let mut rt = code_panel(PAGE);
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    press(&mut rt, PRIMARY);
    press(&mut rt, "Copy code");
    rt.frame(0.1);
    assert_eq!(clipboard.revision(), 0);
    assert!(rt.take_url_requests().is_empty());
    assert!(labelled(&rt, "Copied").is_none());
}

#[test]
fn sign_in_opens_after_a_copy_refusal_but_does_not_claim_a_copy() {
    let mut rt = code_panel(PAGE);
    let clipboard = rune::clipboard::memory();
    clipboard.fail_writes(Some("clipboard unavailable"));
    rt.use_clipboard(&clipboard);

    press(&mut rt, "Copy code");
    let copy_refusal = "The code couldn’t be copied.";
    wait_until(&mut rt, copy_refusal, |rt| {
        top_of(rt, copy_refusal).is_some()
    });
    assert!(rt.take_url_requests().is_empty());

    press(&mut rt, PRIMARY);
    wait_for(&mut rt, REOPEN);
    assert_eq!(rt.take_url_requests(), [PAGE]);
    assert_eq!(clipboard.revision(), 0);
    assert!(
        top_of(
            &rt,
            "The code couldn’t be copied. Type it on GitHub’s page."
        )
        .is_some()
    );
}

#[test]
fn sign_in_stays_on_the_code_if_the_browser_refuses_to_open() {
    let mut rt = code_panel("not a URL");
    let clipboard = rune::clipboard::memory();
    rt.use_clipboard(&clipboard);
    press(&mut rt, PRIMARY);

    let refusal = "The browser didn’t open. The code is copied; press again to try.";
    wait_until(&mut rt, refusal, |rt| top_of(rt, refusal).is_some());
    assert_eq!(clipboard.content().unwrap().text(), CODE);
    assert!(labelled(&rt, PRIMARY).is_some());
    assert!(labelled(&rt, REOPEN).is_none());
    assert!(rt.take_url_requests().is_empty());
}
