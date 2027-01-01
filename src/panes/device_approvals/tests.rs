use super::*;
use crate::holder::pane_key;
use crate::screen_tests::{click, recessed, rect_of, settle, top_of, window_of};
use alfonso_core::model::Source;
use alfonso_core::wire::device_approvals::Answer;
use rune::Runtime;

fn press(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    rt.frame(0.);
}

#[test]
fn device_approvals_draws_only_the_public_parts_of_the_pinned_cards() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        crate::live_device_approval_readings(s);
        let mut cards = s.data.device_approvals.pending();
        cards[0].code = Some("111122223333".into());
        s.data.device_approvals.landed(Ok((cards.into(), vec![])));
        crate::pane_alone(s, Component::DeviceApprovals);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    assert!(recessed(&rt, 2));
    let y = |line| top_of(&rt, line).unwrap_or_else(|| panic!("missing {line}"));
    assert!(
        y("A device wants to join your account")
            < y("A computer is being removed from your account")
    );
    assert!(y("“Office computer”") < y("Cancel request"));
    assert!(y("“Old computer”") < y("8770 3785 4794"));
    // Only the removal card carries a fingerprint; join cards leave it off.
    let fingerprints: Vec<String> = (rt.state.data.device_approvals.pending().iter())
        .map(|card| card.fingerprint.clone())
        .filter(|fingerprint| !fingerprint.is_empty())
        .collect();
    assert!(!fingerprints.is_empty(), "the removal card carries one");
    assert!(!rt.elements().iter().any(|e| {
        [e.text.as_deref(), e.label.as_deref()]
            .into_iter()
            .flatten()
            .any(|s| {
                fingerprints.iter().any(|f| s.contains(f.as_str()))
                    || s.contains("1111 2222 3333")
                    || s.contains("111122223333")
            })
    }));
    let control = |suffix, label| {
        let key = format!("device-{suffix}");
        rt.elements()
            .into_iter()
            .find(|e| {
                e.key.as_deref() == Some(&key)
                    && e.role == "button"
                    && crate::screen_tests::offers(e, label)
            })
            .unwrap()
            .rect
    };
    assert!(control("cancel-2-1", "Cancel removal")[0] < control("approve-2-1", "Remove now")[0]);
    assert!(control("cancel-2-0", "Cancel request")[0] < control("approve-2-0", "Approve")[0]);
    let reached = |rt: &Runtime<App>, index| {
        let key = format!("device-2-{index}");
        rt.elements().iter().any(|e| {
            e.key.as_deref() == Some(&key) && e.border_color != Some(rt.state.palette.rule)
        })
    };
    for (key, index) in [
        (Key::Down, 0),
        (Key::Down, 1),
        (Key::Up, 0),
        (Key::End, 1),
        (Key::Home, 0),
    ] {
        press(&mut rt, key);
        assert!(reached(&rt, index));
    }
    assert!(rect_of(&rt, "device-2-0").is_some());
}

#[test]
fn callosum_recordings_computers_shows_the_unreadable_approval_count_below_readable_requests() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| crate::device_approvals_unreadable(s));
    let line = "1 more request needs a newer Alfonso to be shown.";
    for _ in 0..20 {
        if top_of(&rt, line).is_some() {
            break;
        }
        rt.frame(1. / 60.);
    }
    assert!(top_of(&rt, "Remove now").unwrap() < top_of(&rt, line).unwrap());
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.role == "button" && crate::screen_tests::offers(e, line))
    );
}

#[test]
fn device_approval_actions_wrap_inside_narrow_cards() {
    for width in [312., 332.] {
        let mut rt = window_of((width, 800.));
        rt.update(|s, _| {
            crate::live_device_approval_readings(s);
            crate::pane_alone(s, Component::DeviceApprovals);
        });
        settle(&mut rt, 3);
        let elements = rt.elements();
        for index in 0..2 {
            let get = |key: String| {
                elements
                    .iter()
                    .find(|e| e.key.as_deref() == Some(key.as_str()) && !e.exiting)
                    .unwrap_or_else(|| panic!("missing {key} at {width} points"))
            };
            let [x, y, w, h] = get(format!("device-2-{index}")).rect;
            for action in ["cancel", "approve"] {
                let button = get(format!("device-{action}-2-{index}"));
                let [bx, by, bw, bh] = button.rect;
                assert!(
                    bx >= x && bx + bw <= x + w && by >= y && by + bh <= y + h,
                    "{action} leaves its card at {width} points: {:?} outside {:?}",
                    button.rect,
                    [x, y, w, h]
                );
                assert!(
                    (button.visible[2] - bw).abs() < 0.5,
                    "{action} is horizontally clipped"
                );
            }
        }
    }
}

#[test]
fn check_again_from_the_card_or_t_waits_for_the_shared_read() {
    let mut rt = window_of((900., 700.));
    rt.update(|s, tx| {
        crate::live_device_approval_readings(s);
        let held = &mut s.data.device_approvals;
        let cards = held.pending();
        held.begin_read();
        held.landed(Ok((cards.clone().into(), vec![])));
        held.answers.insert(
            cards[0].id.clone(),
            (
                cards[0].clone(),
                Answer::Unknown("It may have reached your account.".into()),
            ),
        );
        crate::pane_alone(s, Component::DeviceApprovals);
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 3);
    let check = rect_of(&rt, "device-check-2-0").unwrap();
    assert!(rect_of(&rt, "device-approve-2-0").is_none());
    assert!(!rt.state.data.device_approvals.due());
    click(&mut rt, check);
    let held = &rt.state.data.device_approvals;
    assert!(
        held.rechecking() && held.due(),
        "the explicit read is now due"
    );
    assert!(
        rect_of(&rt, "device-approve-2-0").is_none(),
        "the press does not clear the blocked answer"
    );
    rt.update(|s, tx| {
        let held = &mut s.data.device_approvals;
        held.begin_read();
        let pending = held.pending();
        held.landed(Ok((pending.into(), vec![])));
        tx.focus(pane_key(2), false);
    });
    settle(&mut rt, 2);
    assert!(rect_of(&rt, "device-approve-2-0").is_some());
    assert!(!rt.state.data.device_approvals.rechecking());
    press(&mut rt, Key::Text("t".into()));
    assert!(rt.state.data.device_approvals.rechecking());
}

#[test]
fn the_cards_answer_with_compact_commands_the_pane_s_keys_reach() {
    use crate::screen_tests::buttons::{COMPACT, assert_flat, command};
    use crate::ui::action::Weight;
    let mut rt = window_of((900., 700.));
    rt.update(|s, _| {
        crate::live_device_approval_readings(s);
        let held = &mut s.data.device_approvals;
        let cards = held.pending();
        held.begin_read();
        held.landed(Ok((cards.clone().into(), vec![])));
        held.answers.insert(
            cards[0].id.clone(),
            (
                cards[0].clone(),
                Answer::Unknown("It may have reached your account.".into()),
            ),
        );
        crate::pane_alone(s, Component::DeviceApprovals);
    });
    settle(&mut rt, 3);
    for (key, weight) in [
        ("device-check-2-0", Weight::Plain),
        ("device-cancel-2-1", Weight::Plain),
        ("device-approve-2-1", Weight::Primary),
    ] {
        assert_flat(&mut rt, key, weight, COMPACT);
        // The pane's arrows and letters still reach the card's decisions.
        // Check again can also keep focus while a read is in progress.
        assert_eq!(command(&mut rt, key).focusable, key == "device-check-2-0");
    }
}

#[test]
fn device_approvals_distinguishes_unread_failure_empty_and_stale() {
    let mut rt = window_of((760., 170.));
    rt.update(|s, _| {
        crate::pane_alone(s, Component::DeviceApprovals);
        s.model.source = Source::Live;
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Reading…").is_some());
    assert!(!recessed(&rt, 2));
    const REASON: &str = "The account didn’t answer in time.";
    rt.update(|s, _| s.data.device_approvals.landed(Err(REASON.into())));
    rt.frame(0.);
    assert!(top_of(&rt, REASON).is_some());
    assert!(!recessed(&rt, 2));
    rt.update(|s, _| s.data.device_approvals.landed(Ok((vec![].into(), vec![]))));
    rt.frame(0.);
    assert!(top_of(&rt, "No devices are waiting for approval.").is_some());
    assert!(top_of(&rt, REASON).is_none());
    assert!(
        recessed(&rt, 2),
        "a successful empty account read takes the list form"
    );
    rt.update(|s, _| {
        crate::live_device_approval_readings(s);
        let held = &mut s.data.device_approvals;
        let cards = held.pending();
        held.answered(cards[0].clone(), Answer::Taken(Decision::Cancel));
        held.landed(Ok((vec![cards[1].clone()].into(), vec![])));
        held.landed(Err(REASON.into()));
    });
    rt.frame(0.);
    assert!(top_of(&rt, "“Old computer”").is_some());
    assert!(top_of(&rt, "ANSWERED HERE").is_some());
    assert!(
        top_of(
            &rt,
            "“Office computer”: You cancelled it. It won’t join your account."
        )
        .is_some()
    );
    assert!(
        top_of(
            &rt,
            "Showing the requests as last read. The latest read failed."
        )
        .is_some()
    );
}
