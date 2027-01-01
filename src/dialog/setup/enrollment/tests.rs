use alfonso_core::add_computer::Program;
use alfonso_core::gate::Gate;
use rune::{Key, KeyEvent, Mods, Runtime};

use super::{Flow, Page, WORKS, scenes};
use crate::instance::Run;
use crate::screen_tests::{click, physical_return, queue_physical_key, rect_of, settle, window_of};
use crate::state::App;
use crate::test_support::waiting;

mod earlier_work;
mod ordering;

#[test]
fn setup_add_computer_labels_duplicate_names_without_guessing() {
    let recording = include_str!(
        "../../../../fixtures/login-pair-new-computer-v1.1-pretag/two-computers-with-one-name.jsonl"
    );
    let done = recording.lines().last().unwrap();
    let super::lines::Line::Event(super::lines::Add::Done(recorded)) =
        super::lines::add_line(done.as_bytes())
    else {
        panic!("expected a completed addition")
    };
    let (rows, by) = super::computer_names(&recorded.membership, Some(&recorded));
    assert_eq!(rows, ["home-server · 66be3652", "home-server · 0f1e2d3c"]);
    assert_eq!(by.as_deref(), Some("home-server · 66be3652"));
    let make = |rows: &str, by: &str| {
        let json = format!(
            r#"{{"event":"done","account":"x","by":"Studio","accepted":false,"works_with":{rows}{by}}}"#
        );
        match super::lines::add_line(json.as_bytes()) {
            super::lines::Line::Event(super::lines::Add::Done(done)) => done,
            _ => panic!("expected a completed addition"),
        }
    };
    let a =
        r#"{"name":"Studio","connected":true,"fingerprint":"66be3652000000000000000000000000"}"#;
    let added = make(
        &format!("[{a}]"),
        r#", "by_fingerprint":"66be3652000000000000000000000000""#,
    );
    assert_eq!(
        super::computer_names(&added.membership, Some(&added)),
        (vec!["Studio".into()], Some("Studio".into()))
    );
    let added = make(
        r#"[{"name":"Studio","connected":true},{"name":"Studio","connected":false}]"#,
        "",
    );
    assert_eq!(
        super::computer_names(&added.membership, Some(&added)),
        (
            vec!["Studio".into(), "Studio".into()],
            Some("Studio".into())
        )
    );
    let added = make(
        &format!(r#"[{a},{{"name":"Studio","connected":true,"fingerprint":"bad"}}]"#),
        "",
    );
    assert_eq!(
        super::computer_names(&added.membership, Some(&added)).0,
        ["Studio · 66be3652", "Studio"]
    );
    let recording = include_str!("../../../../fixtures/ck-setup-join-v1.1-pretag/same-name.jsonl");
    let super::lines::Line::Event(super::lines::Join::Done(done)) =
        super::lines::join_line(recording.lines().last().unwrap().as_bytes())
    else {
        panic!("expected a completed join");
    };
    assert_eq!(super::computer_names(&done.membership, None).0, ["Studio"]);
    assert_eq!(
        done.hub.sentence.as_deref(),
        Some("This computer already uses Studio · 12345678's message hub.")
    );
}

fn show(rt: &Runtime<App>, words: &str) -> bool {
    rt.elements().iter().any(|e| {
        !e.exiting
            && e.visible[2] > 0.
            && e.visible[3] > 0.
            && e.text.as_ref().is_some_and(|text| text.contains(words))
    })
}

fn until(rt: &mut Runtime<App>, words: &str) {
    for _ in 0..30 {
        if show(rt, words) {
            return;
        }
        settle(rt, 1);
    }
    panic!("the Setup window never showed {words:?}");
}

fn change(rt: &mut Runtime<App>, play: impl FnOnce(&mut Flow)) {
    rt.update(|s, _| {
        let session = s.data.setup.as_mut().unwrap().enrollment.as_mut().unwrap();
        play(&mut session.flow);
    });
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn live_frame(scripted: bool) -> Runtime<App> {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        scenes::show(s, scenes::Sample::Preparing);
        if !scripted {
            s.data.setup.as_mut().unwrap().enrollment = None;
        } else {
            // Treat the code like a live enrollment, not like a drawing sample.
            s.data
                .setup
                .as_mut()
                .unwrap()
                .enrollment
                .as_mut()
                .unwrap()
                .sample = false;
        }
        s.set_run(Run::classify(false, false, scripted, false, false).with_setup(true));
        s.test_clock = Some(std::rc::Rc::new(std::cell::Cell::new(scenes::NOW as i64)));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    until(&mut rt, super::READY);
    if !scripted {
        ordering::wait_for_program(&mut rt, Program::Add);
    }
    rt
}

#[test]
fn setup_add_computer_holds_the_code_and_buttons_in_place() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| scenes::show(s, scenes::Sample::Preparing));
    until(&mut rt, super::READY);
    let keys = [
        "setup-add-code-place",
        "setup-add-sign-in",
        "setup-add-back",
    ];
    let before = keys.map(|key| rect_of(&rt, key).unwrap());
    change(&mut rt, |flow| {
        flow.line(scenes::CODE, scenes::NOW);
    });
    until(&mut rt, "3141 5926 5358");
    assert_eq!(before, keys.map(|key| rect_of(&rt, key).unwrap()));
    change(&mut rt, |flow| {
        flow.line(scenes::TAKEN, scenes::NOW);
    });
    until(&mut rt, super::ALLOW);
    assert_eq!(before, keys.map(|key| rect_of(&rt, key).unwrap()));
    assert!(!show(&rt, "3141 5926 5358"));
}

#[test]
fn setup_add_computer_main_button_keeps_its_anchor_across_pages() {
    use scenes::Sample;

    for size in [(980., 640.), (1280., 820.)] {
        let mut rt = window_of(size);
        rt.update(|s, _| scenes::show(s, Sample::Code));
        until(&mut rt, "3141 5926 5358");
        let anchor = |rt: &Runtime<App>| {
            let [x, y, w, h] = rect_of(rt, super::MAIN).unwrap();
            [x + w, y, h]
        };
        let before = anchor(&rt);
        for (sample, words) in [
            (Sample::Preparing, super::READY),
            (Sample::Taken, super::ALLOW),
            (Sample::Waiting, "Waiting for Maya’s phone"),
            (Sample::Review, "connects after Continue"),
            (Sample::Joined, WORKS),
            (Sample::Question, "Which computer do your others work with?"),
            (Sample::Undo, "Verify it’s you to undo this."),
            (Sample::Refused, "This computer wasn’t added"),
            (Sample::Long, "LongComputerAndAccountNameWithoutSpaces"),
        ] {
            rt.update(|s, _| scenes::show(s, sample));
            until(&mut rt, words);
            assert_eq!(before, anchor(&rt), "button moved on {words}");
            assert_eq!(show(&rt, super::COPIES), matches!(sample, Sample::Undo));
        }
        let [link_x, _, link_w, _] = rect_of(&rt, "setup-add-undo").unwrap();
        let [main_x, _, _, _] = rect_of(&rt, super::MAIN).unwrap();
        assert!(
            link_x + link_w <= main_x,
            "the long identity crowded the main button"
        );
    }
}

#[test]
fn setup_mac_network_note_stays_through_continue_without_moving_the_button() {
    use scenes::Sample;

    let mut rt = window_of((1024., 768.));
    rt.update(|s, _| {
        scenes::show(s, Sample::MacReview);
        s.data
            .setup
            .as_mut()
            .unwrap()
            .enrollment
            .as_mut()
            .unwrap()
            .sample = false;
        s.set_run(Run::classify(false, false, false, false, false).with_setup(true));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    until(&mut rt, super::MAC_NETWORK);
    settle(&mut rt, 35);
    let before = rect_of(&rt, "setup-add-continue").unwrap();
    click(&mut rt, before);
    ordering::wait_for_program(&mut rt, Program::Accept);
    assert!(show(&rt, super::MAC_NETWORK));
    assert_eq!(rect_of(&rt, "setup-add-continue"), Some(before));
    change(&mut rt, |flow| {
        flow.line(br#"{"event":"accepted"}"#, scenes::NOW);
    });
    until(&mut rt, super::GETTING_OTHERS_READY);
    assert!(show(&rt, super::MAC_NETWORK));
    assert_eq!(rect_of(&rt, "setup-add-continue"), Some(before));

    for (sample, mac, words) in [
        (Sample::Joined, true, WORKS),
        (Sample::Review, false, "connects after Continue"),
        (Sample::MacJoining, false, super::GETTING_OTHERS_READY),
    ] {
        rt.update(|s, _| {
            scenes::show(s, sample);
            s.data
                .setup
                .as_mut()
                .unwrap()
                .enrollment
                .as_mut()
                .unwrap()
                .is_mac = mac;
        });
        until(&mut rt, words);
        assert!(!show(&rt, super::MAC_NETWORK));
    }
}

#[test]
fn setup_add_computer_back_and_again_wait_for_the_first_child_at_progress_and_done() {
    for ended in [false, true] {
        let mut rt = live_frame(false);
        let _ = crate::gate::take_authorized();
        change(&mut rt, |flow| {
            flow.line(scenes::CODE, scenes::NOW);
        });
        until(&mut rt, "The code is shown in your own window.");
        key(&mut rt, Key::Escape);
        until(&mut rt, super::REOPEN);
        if ended {
            rt.update(|s, _| {
                s.setup_run
                    .advance(&mut s.data, scenes::STREAM, 14, 18, Some(0))
            });
            until(&mut rt, "CortexKit is set up");
        }
        assert_eq!(rt.state.setup_run.enrollment.closed, 1);
        assert_eq!(rt.state.setup_run.enrollment.started, [Program::Add]);
        rt.update(|_, tx| tx.focus(super::REOPEN_KEY, false));
        settle(&mut rt, 3);
        key(&mut rt, Key::Enter);
        until(&mut rt, super::READY);
        assert_eq!(rt.state.setup_run.enrollment.started, [Program::Add]);
        change(&mut rt, |flow| {
            assert!(!flow.line(scenes::TAKEN, scenes::NOW));
            flow.ended(None);
        });
        settle(&mut rt, 3);
        assert_eq!(
            rt.state.setup_run.enrollment.started,
            [Program::Add, Program::Add]
        );
        assert_eq!(rt.state.setup_run.enrollment.closed, 1);
        let operations = crate::gate::take_authorized();
        assert_eq!(operations.len(), 1);
        assert_eq!(operations[0].kind, "setup.add_computer.reopen");
    }
}

#[test]
fn setup_add_computer_never_exposes_live_secrets_to_a_script() {
    let mut rt = live_frame(true);
    let logs = alfonso_core::log::capture(|| {
        change(&mut rt, |flow| {
            flow.line(scenes::CODE, scenes::NOW);
        });
        until(&mut rt, "The code is shown in your own window.");
        let button = rect_of(&rt, "setup-add-sign-in").unwrap();
        click(&mut rt, button);
        settle(&mut rt, 3);
    });
    let session = rt
        .state
        .data
        .setup
        .as_ref()
        .unwrap()
        .enrollment
        .as_ref()
        .unwrap();
    assert!(matches!(session.flow.page(), Page::Code(_)));
    for output in [
        rt.accessibility_json().to_string(),
        format!("{:?}", rt.elements()),
        format!("{session:?}"),
        format!("{logs:?}"),
        format!("{:?}", rt.state.setup_run.enrollment.started),
        format!("{:?}", crate::gate::take_attempted()),
    ] {
        assert!(!output.contains("314159265358"));
        assert!(!output.contains("3141 5926 5358"));
        assert!(!output.contains("3 1 4 1, 5 9 2 6, 5 3 5 8"));
        assert!(!output.contains("PREVIEWONLY"));
    }
    assert!(rt.state.setup_run.enrollment.started.is_empty());
}

#[test]
fn setup_add_computer_keyboard_switch_closes_the_first_child_before_starting_the_second() {
    let mut rt = live_frame(false);
    assert_eq!(rt.state.setup_run.enrollment.started, [Program::Add]);
    let _ = crate::gate::take_authorized();
    rt.update(|_, tx| tx.focus("setup-add-sign-in", false));
    settle(&mut rt, 2);
    key(&mut rt, Key::Enter);
    until(&mut rt, "Getting sign-in ready…");
    assert_eq!(rt.state.setup_run.enrollment.closed, 1);
    assert_eq!(rt.state.setup_run.enrollment.started, [Program::Add]);
    change(&mut rt, |flow| {
        flow.ended(None);
    });
    settle(&mut rt, 3);
    assert_eq!(
        rt.state.setup_run.enrollment.started,
        [Program::Add, Program::SignIn]
    );
    let operations = crate::gate::take_authorized();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].kind, "setup.add_computer.sign_in");
}

#[test]
fn setup_add_computer_continue_stays_in_place_and_join_waits_for_end() {
    let mut rt = live_frame(false);
    change(&mut rt, |flow| {
        flow.line(scenes::ADDED, scenes::NOW);
        flow.ended(Some(0));
    });
    until(&mut rt, "connects after Continue");
    assert!(show(&rt, "maya@example.test, allowed on Maya’s phone"));
    assert!(!show(&rt, WORKS));
    let observation = waiting::observe(
        &mut rt,
        "setup-add-continue",
        |rt| {
            rt.state
                .setup_run
                .enrollment
                .started
                .contains(&Program::Accept)
        },
        |rt| {
            change(rt, |flow| {
                flow.line(br#"{"event":"accepted"}"#, scenes::NOW);
            })
        },
        |rt| show(rt, super::GETTING_OTHERS_READY),
    );
    assert!(
        observation
            .while_waiting_at(&["setup-add-continue", "setup-add-undo"])
            .is_empty()
    );
    assert_eq!(observation.focus_problem(), None);
    change(&mut rt, |flow| {
        flow.line(
            br#"{"event":"done","accepted":true,"account":"made-up-account","works_with":[]}"#,
            scenes::NOW,
        );
        flow.ended(Some(0));
    });
    assert_eq!(
        rt.state.setup_run.enrollment.started,
        [Program::Add, Program::Accept]
    );
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, scenes::STREAM, 14, 18, Some(0))
    });
    ordering::wait_for_program(&mut rt, Program::Join);
    assert!(show(&rt, super::GETTING_OTHERS_READY));
    assert_eq!(
        rt.state.setup_run.enrollment.started,
        [Program::Add, Program::Accept, Program::Join]
    );
}

#[test]
fn setup_add_computer_return_retries_continues_and_finishes_only_on_fresh_presses() {
    let mut rt = live_frame(false);
    let enter = KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    let _ = crate::gate::take_authorized();
    change(&mut rt, |flow| {
        flow.line(
            r#"{"event":"refused","code":"not_added","message":"This computer wasn’t added."}"#
                .as_bytes(),
            scenes::NOW,
        );
        flow.ended(Some(4));
    });
    until(&mut rt, "This computer wasn’t added.");
    physical_return(&mut rt);
    until(&mut rt, super::READY);
    assert_eq!(
        rt.state.setup_run.enrollment.started,
        [Program::Add, Program::Add]
    );

    change(&mut rt, |flow| {
        flow.line(scenes::ADDED, scenes::NOW);
        flow.ended(Some(0));
    });
    until(&mut rt, "connects after Continue");
    queue_physical_key(&mut rt, enter.clone(), true, false);
    until(&mut rt, "Connecting this computer…");
    queue_physical_key(&mut rt, enter.clone(), true, true);
    settle(&mut rt, 2);
    assert_eq!(
        rt.state.setup_run.enrollment.started,
        [Program::Add, Program::Add, Program::Accept]
    );
    change(&mut rt, |flow| {
        flow.line(br#"{"event":"accepted"}"#, scenes::NOW);
        flow.line(
            br#"{"event":"done","accepted":true,"account":"made-up-account","works_with":[]}"#,
            scenes::NOW,
        );
        flow.ended(Some(0));
    });
    rt.update(|s, _| {
        s.setup_run
            .advance(&mut s.data, scenes::STREAM, 14, 18, Some(0))
    });
    until(&mut rt, "Getting your other computers ready…");
    change(&mut rt, |flow| {
        for line in
            include_str!("../../../../fixtures/ck-setup-join-v1.1-pretag/same-name.jsonl").lines()
        {
            flow.line(line.as_bytes(), scenes::NOW);
        }
        flow.ended(Some(0));
    });
    until(&mut rt, WORKS);
    until(
        &mut rt,
        "This computer already uses Studio · 12345678’s message hub.",
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some("Studio"))
    );
    queue_physical_key(&mut rt, enter.clone(), true, true);
    settle(&mut rt, 2);
    assert!(show(&rt, WORKS));
    queue_physical_key(&mut rt, enter, false, false);
    rt.frame(0.);
    physical_return(&mut rt);
    until(&mut rt, "CortexKit is set up");
    let operations = crate::gate::take_authorized()
        .into_iter()
        .map(|op| op.kind)
        .collect::<Vec<_>>();
    assert_eq!(
        operations,
        ["setup.add_computer.retry", "setup.add_computer.continue"]
    );
}

#[test]
fn setup_add_computer_hub_review_needs_the_chosen_target_and_its_own_press() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        scenes::show(s, scenes::Sample::Question);
        s.data
            .setup
            .as_mut()
            .unwrap()
            .enrollment
            .as_mut()
            .unwrap()
            .sample = false;
        s.set_run(Run::classify(false, false, false, false, false).with_setup(true));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    until(&mut rt, "Which computer do your others work with?");
    let _ = crate::gate::take_authorized();
    let look = rect_of(&rt, "setup-add-look-at-changes").unwrap();
    click(&mut rt, look);
    assert!(rt.state.setup_run.enrollment.hub.started.is_empty());
    rt.update(|_, tx| tx.focus("setup-add-hub-choice-0", false));
    settle(&mut rt, 3);
    key(&mut rt, Key::Down);
    assert!(
        rt.state
            .data
            .setup
            .as_ref()
            .unwrap()
            .enrollment
            .as_ref()
            .unwrap()
            .hub_pick
            .is_none()
    );
    key(&mut rt, Key::Enter);
    assert!(rt.state.setup_run.enrollment.hub.started.is_empty());
    rt.update(|_, tx| tx.focus("setup-add-look-at-changes", false));
    settle(&mut rt, 3);
    key(&mut rt, Key::Enter);
    let driver = &rt.state.setup_run.enrollment.hub;
    assert_eq!(driver.started.len(), 1);
    assert!(driver.started[0].iter().any(|arg| arg == "made-up-laptop"));
    assert_eq!(driver.written, 0, "looking does not answer the review");
    let operations = crate::gate::take_authorized();
    assert_eq!(operations.len(), 1);
    assert_eq!(operations[0].kind, "setup.add_computer.hub_review");
}

#[test]
fn setup_add_computer_old_offer_and_no_offer_keep_the_existing_ending() {
    for stdout in [
        include_str!(
            "../../../../fixtures/setup-add-computer-v1-pretag/stream/add-computer-sign-in.jsonl"
        ),
        include_str!(
            "../../../../fixtures/setup-add-computer-v1-pretag/stream/add-computer-part-failed.jsonl"
        ),
    ] {
        let mut rt = window_of((980., 640.));
        rt.update(|s, _| {
            let owner = s.windows.first_id();
            let recording = crate::source::setup::Recording::Stream {
                stdout,
                lines: usize::MAX,
                exit: Some(0),
            };
            super::super::begin(
                s,
                owner,
                alfonso_core::setup::inputs::Entry::RunAgain,
                Some(recording),
            );
            super::super::show_full(s, owner);
            s.set_run(Run::classify(false, false, false, false, false).with_setup(true));
        });
        until(&mut rt, "CortexKit is set up");
        assert!(show(&rt, "Join your other computers in the app."));
        assert!(!show(&rt, super::READY));
        assert!(rt.state.setup_run.enrollment.started.is_empty());
    }
}
