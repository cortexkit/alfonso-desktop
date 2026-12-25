use alfonso_core::gate::Gate;
use alfonso_core::panes::computers::desktop::{Action, Joining, Way};
use alfonso_core::panes::device_approvals::{approve_here, dialog::operation};
use alfonso_core::wire::Op;
use alfonso_core::wire::device_approvals::{Card, Decision};
use alfonso_fed::{LeaveEnd, PendingApproval, RuntimeState};
use serde_json::{Value, json};

use super::*;
use crate::panes::device_approvals::calls::{Calls, land_op, requests};
use crate::screen_tests::rect_of;
use crate::source::desktop_account::Driver;

mod key_store;

fn account_window(state: RuntimeState) -> Runtime<App> {
    let mut rt = window_of((1200., 1100.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        s.panes.computers.account = Driver::for_test(state);
        *s.windows.first_mut().window_active = true;
    });
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    rt
}

#[test]
fn sign_in_can_only_send_through_the_input_gate() {
    let mut rt = account_window(RuntimeState::NotJoined { reason: None });
    crate::gate::take_authorized();
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    press(&mut rt, Key::Text("i".into()));
    assert!(labelled(&rt, "Passkey").is_some());
    press(&mut rt, Key::Text("5".into()));
    assert!(
        rt.state.panes.computers.account.requests.is_empty(),
        "an unsettled key sent sign-in"
    );
    assert!(crate::gate::take_authorized().is_empty());
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    press(&mut rt, Key::Text("5".into()));
    assert_eq!(
        rt.state.panes.computers.account.requests,
        [Action::Way(Way::Passkey)]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [Action::Way(Way::Passkey).operation("").unwrap()]
    );
    press(&mut rt, Key::Escape);
    assert!(labelled(&rt, "Join your account").is_some());
}

#[test]
fn clicking_cancel_or_send_code_returns_focus_without_a_ring() {
    for control in ["Cancel", "Send code"] {
        let mut rt = account_window(RuntimeState::NotJoined { reason: None });
        rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
        let pane = pane_id(&rt);
        press(&mut rt, Key::Text("i".into()));
        if control == "Send code" {
            press(&mut rt, Key::Text(Way::Email.key().into()));
            let field = format!("desktop-{pane}-field-Address");
            let at = crate::screen_tests::rect_of(&rt, &field).expect("the email field is drawn");
            click(&mut rt, at);
            rt.ime(rune::Ime::Commit("sample@example.test".into()));
            rt.frame(0.);
        }
        let button = labelled(&rt, control).expect("the account control is drawn");
        click(&mut rt, button);
        let pane = pane_key(pane);
        let focused = rt
            .elements()
            .into_iter()
            .find(|el| el.key.as_deref() == Some(&pane) && el.focused)
            .unwrap_or_else(|| panic!("{control} did not focus the pane"));
        assert!(!focused.focus_visible, "{control} made focus visible");
        if control == "Send code" {
            assert!(
                rt.state
                    .panes
                    .computers
                    .account
                    .requests
                    .contains(&Action::Submit(
                        alfonso_core::panes::computers::desktop::Asks::Address,
                    ))
            );
        }
    }
}

#[test]
fn leave_needs_the_full_hold_and_sends_only_once() {
    let mut rt = account_window(RuntimeState::Joined {
        device_list_revision: 1,
        pairing: None,
    });
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    crate::gate::take_authorized();
    let at = labelled(&rt, "Hold to leave your account").expect("leave control");
    click(&mut rt, at);
    rt.frame(3.2);
    assert!(
        rt.state.panes.computers.account.requests.is_empty(),
        "a click sent leave without its hold"
    );
    crate::gate::take_authorized();
    let [x, y, w, h] = at;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    assert!(rt.state.windows.first().holds.is_holding());
    rt.frame(1.49);
    assert!(
        rt.state.panes.computers.account.requests.is_empty(),
        "leave sent before 1.5 seconds"
    );
    for _ in 0..3 {
        rt.frame(0.1);
    }
    assert_eq!(rt.state.panes.computers.account.requests, [Action::Leave]);
    assert_eq!(
        crate::gate::take_authorized(),
        [Action::Leave.operation("").unwrap()]
    );
    rt.pointer_up(x, y);
    rt.frame(3.2);
    assert_eq!(rt.state.panes.computers.account.requests, [Action::Leave]);
}

const MAY_BE_LISTED: &str =
    "This app may still be in your account's list of devices. You can remove it there.";

fn joined() -> RuntimeState {
    RuntimeState::Joined {
        device_list_revision: 1,
        pairing: None,
    }
}

/// Leaves the account, and waits until the card offers to join it again.
fn leave(rt: &mut Runtime<App>, end: LeaveEnd) {
    rt.update(|s, _| s.panes.computers.account.record_left(end));
    settle(rt, 3);
    assert!(labelled(rt, "Join your account").is_some(), "{end:?}");
}

#[test]
fn only_an_unsure_leave_says_the_account_may_still_list_the_app_until_it_joins_again() {
    for (end, said) in [
        (LeaveEnd::Gone, false),
        (LeaveEnd::NotAsked, false),
        (LeaveEnd::Unsure, true),
    ] {
        let mut rt = account_window(joined());
        assert!(top_of(&rt, MAY_BE_LISTED).is_none());
        leave(&mut rt, end);
        assert_eq!(top_of(&rt, MAY_BE_LISTED).is_some(), said, "{end:?}");
        if !said {
            continue;
        }
        let words = top_of(
            &rt,
            "Join your account to see the ones on your other computers too.",
        );
        assert!(words < top_of(&rt, MAY_BE_LISTED), "the line stands below");
        // A second leave, to finish one that stopped halfway, has nothing
        // left to ask with and learns nothing new.
        leave(&mut rt, LeaveEnd::NotAsked);
        assert!(top_of(&rt, MAY_BE_LISTED).is_some());

        for state in [joined(), RuntimeState::NotJoined { reason: None }] {
            rt.update(|s, _| s.panes.computers.account.record_state(state.clone()));
            settle(&mut rt, 3);
            assert!(top_of(&rt, MAY_BE_LISTED).is_none(), "{state:?}");
        }
        assert!(labelled(&rt, "Join your account").is_some());
    }
}

#[test]
fn leaving_the_page_ends_the_line_that_the_account_may_still_list_the_app() {
    let mut rt = account_window(joined());
    let go = |rt: &mut Runtime<App>, place: &str| {
        rt.update(|s, tx| s.open_view_keyed(place, tx));
        settle(rt, 3);
    };
    // The leave ends while the person is on another page, so the line waits
    // for them to come back.
    go(&mut rt, crate::views::SETTINGS_PLACE);
    rt.update(|s, _| s.panes.computers.account.record_left(LeaveEnd::Unsure));
    settle(&mut rt, 3);
    go(&mut rt, crate::views::COMPUTERS_PLACE);
    assert!(top_of(&rt, MAY_BE_LISTED).is_some());

    go(&mut rt, crate::views::SETTINGS_PLACE);
    go(&mut rt, crate::views::COMPUTERS_PLACE);
    assert!(labelled(&rt, "Join your account").is_some());
    assert!(top_of(&rt, MAY_BE_LISTED).is_none());
}

#[test]
fn approval_shows_a_spoken_code_and_scripted_cancel_cannot_send() {
    let mut rt = account_window(RuntimeState::Pending(PendingApproval {
        enrollment_id: "01ARZ3NDEKTSV4RRFFQ69G5FAW".into(),
        fingerprint: "8b5391699779104ad11d3b6f1eac7bd57ff27610650560a3177a3da8b9dc8dd9".into(),
        code: Some("418207963551".into()),
        expires_at: None,
        next_poll_at: None,
    }));
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.windows.first_mut().gate.look_only();
    });
    assert!(rt.elements().into_iter().any(|element| {
        element.label.as_deref() == Some("Code 418 207 963 551") && !element.exiting
    }));
    let cancel = labelled(&rt, "Cancel the request").expect("cancel control");
    click(&mut rt, cancel);
    press(&mut rt, Key::Text("x".into()));
    assert!(rt.state.panes.computers.account.requests.is_empty());
}

#[test]
fn pairing_key_on_a_computer_outside_the_account_sends_neither_half() {
    let mut rt = account_window(RuntimeState::Joined {
        device_list_revision: 1,
        pairing: None,
    });
    crate::gate::take_authorized();
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.computers.account.own = Some("0a0b0c0d0e0f00010203040506070809".into());
        s.computer_call = Some(Box::new(|op, _, _| panic!("invalid target sent {op:?}")));
    });
    press(&mut rt, Key::Down);
    assert_eq!(pick_label(&rt).as_deref(), Some("Office Mac"));
    press(&mut rt, Key::Right);
    press(&mut rt, Key::Text("o".into()));
    assert!(crate::gate::take_authorized().is_empty());
    assert!(rt.state.panes.computers.account.requests.is_empty());
    assert!(rt.state.panes.computers.adding.is_none());
    assert!(labelled(&rt, "Pair this app").is_none());
    assert!(top_of(&rt, rules::desktop::MEMBER).is_some());
}

#[test]
fn active_app_pairing_is_visible_and_answerable_with_every_computer_row_closed() {
    let mut rt = account_window(RuntimeState::Joined {
        device_list_revision: 1,
        pairing: None,
    });
    let pane = pane_id(&rt);
    rt.update(|s, _| {
        let computer = s
            .data
            .computers
            .read
            .as_ref()
            .unwrap()
            .as_ref()
            .unwrap()
            .devices
            .iter()
            .find(|c| c.state == "paired")
            .unwrap();
        s.panes.computers.account.show_code_for_test(
            computer.fingerprint.clone(),
            computer.name.clone(),
            "604118",
        );
        *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s));
    });
    settle(&mut rt, 2);
    assert!(
        rt.state
            .windows
            .first()
            .panes
            .computers
            .open(pane)
            .is_none()
    );
    assert!(top_of(&rt, "Pairing id").is_none());
    assert!(
        rt.elements().iter().any(|element| {
            element.label.as_deref() == Some("Code 604 118") && !element.exiting
        })
    );
    assert!(labelled(&rt, "They don’t match").is_some());
    crate::gate::take_attempted();
    press(&mut rt, Key::Text("n".into()));
    assert_eq!(
        crate::gate::take_attempted(),
        [Action::Answer(false).operation("").unwrap()]
    );
    assert!(
        rt.state
            .windows
            .first()
            .panes
            .computers
            .open(pane)
            .is_none()
    );
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Right);
    assert!(top_of(&rt, "Pairing this app with Office Mac…").is_some());
    assert!(labelled(&rt, "Pair this app").is_none());
}

#[test]
fn long_account_text_and_controls_stay_inside_their_areas() {
    use super::desktop::scenes::{Step, show};

    let mut overflow = Vec::new();
    for size in [(1100., 1000.), (760., 900.)] {
        let mut rt = window_of(size);
        rt.update(|s, _| show(s, Step::Long));
        settle(&mut rt, 3);
        let pane = pane_id(&rt);
        let elements = rt.elements();

        for (key, name_line, controls) in [
            ("account-steps", "No answer came back", &[][..]),
            (
                "desktop-pair-panel",
                "Pairing this app with",
                &["They match", "They don’t match", "Cancel"][..],
            ),
        ] {
            let card_key = format!("computers-{pane}-{key}");
            let card = elements
                .iter()
                .find(|e| e.key.as_deref() == Some(card_key.as_str()) && !e.exiting)
                .unwrap_or_else(|| panic!("{key} missing at {size:?}"));
            let path = format!("{}/", card.path);
            let descendants = || {
                elements
                    .iter()
                    .filter(|e| !e.exiting && e.path.starts_with(&path))
            };
            assert!(descendants().any(|e| {
                e.text
                    .as_ref()
                    .is_some_and(|text| text.starts_with(name_line))
            }));
            for &label in controls {
                assert!(
                    descendants().any(|e| e.role == "button" && e.label.as_deref() == Some(label)),
                    "{label} missing from {key} at {size:?}"
                );
            }

            let right = card.rect[0] + card.rect[2];
            for e in descendants() {
                let edge = if let Some([width, _]) = e.text_size {
                    assert!(!e.text_cut, "{key} cut {:?} at {size:?}", e.text);
                    e.rect[0] + e.inset[0] + width
                } else if e.role == "button" {
                    e.rect[0] + e.rect[2]
                } else {
                    continue;
                };
                if edge > right + 0.5 {
                    let label = e.text.as_deref().or(e.label.as_deref()).unwrap_or_default();
                    let prefix: String = label.chars().take(64).collect();
                    overflow.push(format!(
                        "{key} at {size:?}: {prefix:?} ends at {edge}, beyond card edge {right}"
                    ));
                }
            }
        }
        assert!(labelled(&rt, "Hold to leave your account").is_some());
    }
    assert!(overflow.is_empty(), "{}", overflow.join("\n"));
}

/// The Computers place while this app's request to join waits. This
/// computer's Device approvals lists that request (under the name the app
/// gives it), another device's join and a removal; answers and reads go to a
/// test connection.
fn own_request_window() -> (Runtime<App>, Card) {
    let mut rt = window_of((1200., 1100.));
    let mut own = None;
    rt.update(|s, _| {
        crate::live_device_approval_readings(s);
        crate::live_computers_readings(s);
        s.show_view_keyed("Computers");
        let held = &mut s.data.device_approvals;
        let mut cards = held.pending();
        cards[0].device_name = "Alfonso on mac-garden".into();
        let mut other = cards[0].clone();
        other.id = "01ARZ3NDEKTSV4RRFFQ69G5FAZ".into();
        other.device_name = "Office computer".into();
        cards.insert(1, other);
        // A read has just landed, so none goes out before the test's own.
        held.begin_read();
        held.landed(Ok((cards.clone(), vec![])));
        s.panes.computers.account = Driver::for_test(RuntimeState::Pending(PendingApproval {
            enrollment_id: cards[0].id.clone(),
            // This app knows its fingerprint from its own keys; join cards
            // no longer carry it.
            fingerprint: alfonso_core::wire::device_approvals::tests::OWN_FINGERPRINT.into(),
            code: Some("4182-0796-3551".into()),
            expires_at: None,
            next_poll_at: None,
        }));
        s.computer_calls = Some(Calls::default());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        *s.windows.first_mut().window_active = true;
        own = Some(cards[0].clone());
    });
    settle(&mut rt, 3);
    (rt, own.expect("the own card"))
}

fn answers(rt: &Runtime<App>) -> Vec<Value> {
    requests(rt)
        .into_iter()
        .filter(|(op, _)| *op == Op::CallosumDeviceApprovalAnswer)
        .map(|(_, body)| body)
        .collect()
}

fn own_answer(own: &Card) -> Value {
    json!({
        "method": "callosum.device_approval_answer",
        "params": {"kind": "join", "decision": "approve", "id": own.id, "code": "418207963551"},
    })
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    top_of(rt, words).is_some()
}

/// Where a card's button that a screen reader calls `label` is drawn. The
/// cards' buttons take no keyboard focus of their own: the pane holds the
/// keyboard, and its shortcuts answer the card reached.
fn button(rt: &Runtime<App>, label: &str) -> Option<[f32; 4]> {
    rt.elements()
        .into_iter()
        .find(|e| e.role == "button" && e.label.as_deref() == Some(label) && !e.exiting)
        .map(|e| e.rect)
}

const BELOW: &str = "This computer is in your account, so you can approve it below.";

#[test]
fn the_apps_own_request_is_approved_here_in_one_press_through_the_gate() {
    let (mut rt, own) = own_request_window();
    assert!(shows(&rt, "This app’s own request"));
    assert!(shows(&rt, "Waiting for approval") && shows(&rt, BELOW));
    assert!(
        shows(&rt, "4182 0796 3551"),
        "the code stays for the phone and other computers"
    );
    assert!(
        !shows(
            &rt,
            "To answer, type the 12-digit code “Alfonso on mac-garden” shows on its own screen."
        ),
        "the own card asks for no code"
    );
    assert!(
        shows(
            &rt,
            "To answer, type the 12-digit code “Office computer” shows on its own screen."
        ),
        "another device's join still asks for its code"
    );
    let approve = button(&rt, approve_here()).expect("the own card's approval");

    rt.update(|s, _| *s.windows.first_mut().gate = Gate::default());
    click(&mut rt, approve);
    assert!(
        answers(&rt).is_empty(),
        "an unsettled gate lets nothing out"
    );
    crate::gate::take_authorized();
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        *s.windows.first_mut().presses = Default::default();
    });
    click(&mut rt, approve);
    assert_eq!(answers(&rt), [own_answer(&own)]);
    assert_eq!(
        crate::gate::take_authorized(),
        [operation(&own, Decision::Approve)]
    );
    assert!(
        rt.state.windows.first().dialog.is_none(),
        "one press, no question"
    );
    assert!(rect_of(&rt, "device-answer-code").is_none());
    assert!(
        shows(&rt, "Sending…") && button(&rt, approve_here()).is_none(),
        "nothing is left to press again while the answer is on its way"
    );

    // The other join is below the pane's visible area, so the keyboard
    // reaches it rather than a click.
    focus_approvals(&mut rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Text("a".into()));
    assert!(
        rect_of(&rt, "device-answer-code").is_some(),
        "another device's join opens its question with the code entry"
    );
    assert_eq!(answers(&rt).len(), 1);
}

/// Gives the keyboard to the Device approvals pane beside Computers.
fn focus_approvals(rt: &mut Runtime<App>) {
    let pane = rt
        .state
        .view()
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::DeviceApprovals)
        .expect("Device approvals is in the Computers place")
        .0;
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(rt, 2);
}

#[test]
fn the_question_for_the_apps_own_request_needs_no_code_either() {
    let (mut rt, own) = own_request_window();
    focus_approvals(&mut rt);
    press(&mut rt, Key::Down);
    press(&mut rt, Key::Text("a".into()));
    assert!(
        rt.state.windows.first().dialog.is_some(),
        "the shortcut opens the question"
    );
    assert!(rect_of(&rt, "device-answer-code").is_none());
    let send = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("device-answer-send") && !e.exiting)
        .expect("the question's answer button");
    assert_eq!(send.label.as_deref(), Some(approve_here()));
    assert!(answers(&rt).is_empty(), "opening it sends nothing");
    press(&mut rt, Key::Enter);
    assert_eq!(answers(&rt), [own_answer(&own)]);
}

#[test]
fn once_this_computer_approves_the_join_card_says_approved_until_the_join_finishes() {
    let (mut rt, _) = own_request_window();
    let approve = button(&rt, approve_here()).expect("the own card's approval");
    click(&mut rt, approve);
    land_op(
        &mut rt,
        Op::CallosumDeviceApprovalAnswer,
        Ok(br#"{"outcome":"taken"}"#.to_vec()),
    );
    assert!(
        shows(&rt, "Finishing joining your account…"),
        "the account took it, though this app's account library has not read that yet"
    );
    land_op(
        &mut rt,
        Op::CallosumDeviceApprovalsRead,
        Ok(br#"{"approvals":[]}"#.to_vec()),
    );
    settle(&mut rt, 2);
    assert!(matches!(
        rt.state.panes.computers.account.joining(None),
        Some(Joining::Approving { .. })
    ));
    assert!(!shows(&rt, "This app’s own request"), "its card is gone");
    assert!(shows(&rt, "Approved") && shows(&rt, "Finishing joining your account…"));
    for gone in ["Waiting for approval", BELOW, "4182 0796 3551"] {
        assert!(!shows(&rt, gone), "{gone} still shows");
    }
    assert!(labelled(&rt, "Cancel the request").is_none());
}

/// A screen reader's Approve on a device's request has the computer ask the
/// person first, by the device's name.
#[test]
fn a_screen_readers_device_approval_is_confirmed_first() {
    use crate::source::screen_reader::played::{Control, asks_first, key_of};
    asks_first(
        &mut || own_request_window().0,
        &Control {
            key: &|rt| key_of(rt, approve_here()),
            readies: false,
            question: "Approve Alfonso on mac-garden",
            sent: &|rt| answers(rt).len(),
        },
    );
}
