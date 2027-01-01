use alfonso_core::gate::Gate;
use alfonso_core::panes::computers::desktop::{Action, Joining, Way};
use alfonso_core::panes::device_approvals::{approve_here, dialog::operation};
use alfonso_core::wire::Op;
use alfonso_core::wire::device_approvals::{Card, Decision};
use alfonso_fed::{LeaveEnd, PendingApproval, RuntimeState};
use serde_json::{Value, json};

use super::*;
use crate::panes::device_approvals::calls::{Calls, land_op, requests};
use crate::screen_tests::{offering, rect_of};
use crate::source::desktop_account::Driver;

mod key_store;

#[test]
fn computers_ended_account_card_names_both_reasons_and_waits_for_the_hold() {
    use alfonso_core::panes::computers::desktop as rules;
    use alfonso_fed::AccountEnded;

    let mut rt = account_window(RuntimeState::Joined {
        device_list_revision: 0,
        pairing: None,
    });
    assert!(top_of(&rt, rules::ACCOUNT_ENDED).is_none());
    for (reason, words) in [
        (AccountEnded::Removed, rules::APP_REMOVED_REASON),
        (AccountEnded::SignInEnded, rules::SIGN_IN_ENDED_REASON),
    ] {
        rt.update(|s, _| s.panes.computers.account.ended = Some(reason));
        settle(&mut rt, 3);
        assert!(top_of(&rt, rules::ACCOUNT_ENDED).is_some());
        assert!(top_of(&rt, words).is_some());
        assert!(top_of(&rt, rules::MEMBER).is_none());
        let join = labelled(&rt, rules::JOIN_AGAIN).expect("Join again is shown");
        click(&mut rt, join);
        settle(&mut rt, 3);
        assert!(top_of(&rt, rules::REMOVE_BEFORE_JOIN).is_some());
        assert!(labelled(&rt, "Remove them").is_some());
        assert!(rt.state.panes.computers.account.requests.is_empty());
        press(&mut rt, Key::Escape);
        assert_eq!(rt.state.panes.computers.account.ended, Some(reason));
    }
}

/// Somebody who removed the whole computer isn't told about the app alone.
#[test]
fn computers_ended_account_card_names_the_computer_when_it_was_removed_too() {
    use alfonso_core::account_login::Standing;
    use alfonso_core::panes::computers::desktop as rules;

    let mut rt = account_window(RuntimeState::Joined {
        device_list_revision: 0,
        pairing: None,
    });
    for (standing, computer) in [
        (Standing::NotIn, true),
        (Standing::Removed("old-account".into()), true),
        (Standing::In("account".into()), false),
    ] {
        rt.update(|s, _| {
            s.panes.computers.account.ended = Some(alfonso_fed::AccountEnded::Removed);
            s.panes.computers.add_here =
                crate::source::account_login::Driver::pictured(Some(standing), None);
        });
        settle(&mut rt, 3);
        let shows = |words| top_of(&rt, words).is_some();
        assert_eq!(shows(rules::COMPUTER_REMOVED_REASON), computer);
        assert_eq!(shows(rules::APP_REMOVED_REASON), !computer);
    }
}

fn account_window(state: RuntimeState) -> Runtime<App> {
    account_window_in((1200., 1100.), state)
}

fn account_window_in(size: (f32, f32), state: RuntimeState) -> Runtime<App> {
    let mut rt = window_of(size);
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

/// Whether what the person types goes to the element `key`.
pub(super) fn has_keyboard(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .into_iter()
        .any(|el| el.key.as_deref() == Some(key) && el.focused)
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

/// "Sign in…" on another page, such as Backup & Restore.
#[test]
fn a_sign_in_from_elsewhere_shows_the_ways_at_once_and_sends_nothing() {
    use crate::area::{Computers, Go, go};

    let account = || Go::Computers {
        on: Computers::Account,
    };
    let mut rt = account_window(RuntimeState::NotJoined { reason: None });
    rt.update(|s, tx| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.press_view(crate::views::place_key("Fleet"), tx);
    });
    settle(&mut rt, 3);
    assert!(labelled(&rt, "Passkey").is_none());
    rt.update(|s, tx| go(s, account(), tx));
    settle(&mut rt, 4);
    assert!(labelled(&rt, "Passkey").is_some());
    let pane = pane_id(&rt);
    assert!(has_keyboard(&rt, &pane_key(pane)));
    assert!(rt.state.panes.computers.account.requests.is_empty());
    press(&mut rt, Key::Text("5".into()));
    assert_eq!(
        rt.state.panes.computers.account.requests,
        [Action::Way(Way::Passkey)]
    );
    // A second "Sign in…" leaves the sign-in that is under way as it is.
    rt.update(|s, tx| go(s, account(), tx));
    settle(&mut rt, 4);
    assert_eq!(rt.state.panes.computers.account.requests.len(), 1);
    assert_ne!(
        super::super::desktop::joining(&rt.state),
        Some(Joining::Choosing)
    );
}

#[test]
fn sign_in_about_links_take_pointer_and_keyboard_without_sending_sign_in() {
    use crate::panes::document::outside::Action::Web;

    let mut rt = account_window(RuntimeState::NotJoined { reason: None });
    rt.update(|s, _| {
        s.documents.outside = Some(Vec::new());
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    press(&mut rt, Key::Text("i".into()));
    let privacy = "Privacy, opens in your browser";
    let terms = "Terms, opens in your browser";
    settle(&mut rt, 3);
    let pane = pane_id(&rt);
    let expected = [
        Web("https://cortexkit.io/privacy".into()),
        Web("https://cortexkit.io/terms".into()),
    ];
    let at = labelled(&rt, privacy).expect("Privacy is offered under the ways");
    click(&mut rt, at);
    assert_eq!(
        rt.state.documents.outside.as_deref().unwrap(),
        &expected[..1]
    );
    rt.update(|_, tx| tx.focus(pane_key(pane), false));
    settle(&mut rt, 2);
    for link in ["Privacy", "Terms"] {
        press(&mut rt, Key::Tab);
        assert!(has_keyboard(
            &rt,
            &format!("computers-{pane}-account-{link}")
        ));
    }
    press(&mut rt, Key::Enter);
    assert_eq!(rt.state.documents.outside.as_deref().unwrap(), expected);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let at = labelled(&rt, terms).expect("link still drawn in look-only");
    click(&mut rt, at);
    assert_eq!(rt.state.documents.outside.as_deref().unwrap(), expected);
    assert!(rt.state.panes.computers.account.requests.is_empty());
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
            assert!(has_keyboard(&rt, &field), "the address goes to its field");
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

/// Most often only a letter of an address is wrong, so the person corrects it
/// and doesn't type it again. A code is never kept.
#[test]
fn trying_again_with_an_email_has_the_address_typed_before() {
    let mut rt = account_window(RuntimeState::NotJoined { reason: None });
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let field = format!("desktop-{}-field-Address", pane_id(&rt));
    let holds = |rt: &Runtime<App>| {
        let mut elements = rt.elements().into_iter();
        elements.any(|e| !e.exiting && e.text.as_deref() == Some("sample@exmaple.test"))
    };
    for first in [true, false] {
        press(&mut rt, Key::Text("i".into()));
        press(&mut rt, Key::Text(Way::Email.key().into()));
        settle(&mut rt, 2);
        assert!(has_keyboard(&rt, &field));
        assert_eq!(holds(&rt), !first);
        if first {
            rt.ime(rune::Ime::Commit("sample@exmaple.test".into()));
            rt.frame(0.);
            assert!(holds(&rt));
            // Nothing stands behind the account here, so this fails at once.
            press(&mut rt, Key::Enter);
            settle(&mut rt, 2);
            assert!(labelled(&rt, "Try again").is_some());
        }
    }
    // The old address is selected, so another one takes its place.
    rt.ime(rune::Ime::Commit("other@example.test".into()));
    rt.frame(0.);
    assert!(!holds(&rt));
    let shows = |words: &str| {
        rt.elements()
            .iter()
            .any(|e| e.text.as_deref() == Some(words))
    };
    assert!(shows("other@example.test"));
}

/// The card stands below every computer and phone, so on a small window its
/// steps would come up under the pane's edge, with nothing to say so.
#[test]
fn each_step_of_signing_in_comes_into_sight_whole() {
    let mut rt = account_window_in((980., 480.), RuntimeState::NotJoined { reason: None });
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    let pane = pane_id(&rt);
    let steps = format!("computers-{pane}-account-steps");
    let whole = |rt: &Runtime<App>| {
        let of = |key: &str| rect_of(rt, key).unwrap_or_else(|| panic!("{key} isn't drawn"));
        let (pane, step) = (of(&pane_key(pane)), of(&steps));
        step[1] >= pane[1] && step[1] + step[3] <= pane[1] + pane[3]
    };
    // And again after it was left: the step is new to the eye then.
    for _ in 0..2 {
        press(&mut rt, Key::Text("i".into()));
        settle(&mut rt, 40);
        assert!(labelled(&rt, "Passkey").is_some());
        assert!(whole(&rt), "the ways to sign in");
        press(&mut rt, Key::Text(Way::Email.key().into()));
        settle(&mut rt, 40);
        assert!(has_keyboard(&rt, &format!("desktop-{pane}-field-Address")));
        assert!(whole(&rt), "the address");
        press(&mut rt, Key::Escape);
        press(&mut rt, Key::Escape);
        rt.wheel(490., 300., 4000.);
        settle(&mut rt, 40);
        rt.frame(1.1);
        settle(&mut rt, 2);
        assert!(labelled(&rt, "Passkey").is_none());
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
    "This app may still be in your account’s list of devices. You can remove it there.";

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
            "Join your account to see the chats, permissions and settings of your other computers too.",
        );
        assert!(
            words.unwrap() < top_of(&rt, MAY_BE_LISTED).unwrap(),
            "the line stands below"
        );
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
        account_id: "01K00000000000000000000AA1".into(),
        enrollment_id: "01ARZ3NDEKTSV4RRFFQ69G5FAW".into(),
        fingerprint: "8b5391699779104ad11d3b6f1eac7bd57ff27610650560a3177a3da8b9dc8dd9".into(),
        code: Some("418207963551".into()),
        activate_after_ms: None,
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

/// The request was approved, but the answer to it couldn't be checked: the card
/// says so in place of the code, and can ask again at once or cancel.
#[test]
fn an_approved_request_with_an_unproven_key_says_so_and_can_be_tried_again() {
    let mut rt = account_window(RuntimeState::Pending(PendingApproval {
        account_id: "01K00000000000000000000AA1".into(),
        enrollment_id: "01ARZ3NDEKTSV4RRFFQ69G5FAW".into(),
        fingerprint: "8b5391699779104ad11d3b6f1eac7bd57ff27610650560a3177a3da8b9dc8dd9".into(),
        code: Some("418207963551".into()),
        activate_after_ms: None,
        expires_at: None,
        next_poll_at: None,
    }));
    let unproven = |rt: &mut Runtime<App>, unproven| {
        rt.update(|s, _| s.panes.computers.account.record_key_unproven(unproven));
        settle(rt, 3);
    };
    rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    crate::gate::take_authorized();
    let words = "This computer couldn’t check that the answer came from CortexKit, so nothing was \
                 saved. Try again from another network.";
    assert!(top_of(&rt, words).is_none());

    unproven(&mut rt, true);
    assert!(top_of(&rt, words).is_some() && top_of(&rt, "Joining your account").is_some());
    assert!(top_of(&rt, "Waiting for approval").is_none());
    assert!(top_of(&rt, "418 207 963 551").is_none());
    let again = labelled(&rt, "Try again").expect("Try again");
    click(&mut rt, again);
    press(&mut rt, Key::Enter);
    let collect = Action::Collect;
    assert_eq!(
        rt.state.panes.computers.account.requests,
        [collect, collect]
    );
    assert!(
        crate::gate::take_authorized().is_empty(),
        "nothing new is asked for"
    );
    press(&mut rt, Key::Text("x".into()));
    let cancel = Action::CancelJoin;
    assert_eq!(
        rt.state.panes.computers.account.requests,
        [collect, collect, cancel]
    );
    assert_eq!(
        crate::gate::take_authorized(),
        [cancel.operation("").unwrap()]
    );

    unproven(&mut rt, false);
    assert!(top_of(&rt, words).is_none());
    assert!(top_of(&rt, "Waiting for approval").is_some());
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
        held.landed(Ok((cards.clone().into(), vec![])));
        s.panes.computers.account = Driver::for_test(RuntimeState::Pending(PendingApproval {
            account_id: "01K00000000000000000000AA1".into(),
            enrollment_id: cards[0].id.clone(),
            // This app knows its fingerprint from its own keys; join cards
            // no longer carry it.
            fingerprint: alfonso_core::wire::device_approvals::tests::OWN_FINGERPRINT.into(),
            code: Some("4182-0796-3551".into()),
            activate_after_ms: None,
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
    let mut buttons = rt.elements();
    buttons.retain(|e| e.role == "button");
    offering(&buttons, label).map(|at| buttons[at].rect)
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
    // The button keeps its place while the answer is on its way, and takes
    // no second press.
    assert_eq!(button(&rt, approve_here()), Some(approve));
    click(&mut rt, approve);
    assert_eq!(answers(&rt).len(), 1);
    assert!(crate::gate::take_authorized().is_empty());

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

mod address_has_account {
    use std::time::{Duration, Instant};

    use alfonso_core::panes::computers::desktop::Asks;
    use alfonso_fed::login::SecondAccount;

    use super::*;
    use crate::source::desktop_account::Started;
    use crate::source::desktop_account::deletion::{Answer, Call};

    const ONE_WAY: &str =
        "This address already has a CortexKit account. Sign in with GitHub, as you did before.";
    const TWO_WAYS: &str = "This address already has a CortexKit account. Sign in with GitHub or a passkey, as you did before.";
    const SECOND: &str = "Open a second account anyway";

    fn click_desktop(rt: &mut Runtime<App>, suffix: &str) {
        let key = format!("computers-{}-{suffix}", pane_id(rt));
        for _ in 0..15 {
            if let Some(rect) = rect_of(rt, &key) {
                click(rt, rect);
                return;
            }
            rt.frame(0.);
        }
        panic!("{key} isn't drawn");
    }

    fn type_field(rt: &mut Runtime<App>, field: &str, text: &str) {
        for _ in 0..15 {
            if has_keyboard(rt, field) {
                rt.ime(rune::Ime::Commit(text.into()));
                rt.frame(0.);
                return;
            }
            rt.frame(0.);
        }
        panic!("{field} has no keyboard");
    }

    fn device_started(handle: &str) -> Answer {
        Answer::Started(Ok(Started::Device {
            handle: handle.into(),
            code: "WDJB-MJHT".into(),
            page: "https://example.test/device".into(),
            interval: Duration::from_secs(5),
            ends: Instant::now() + Duration::from_secs(600),
        }))
    }

    fn email_code_window(ways: Vec<Way>) -> Runtime<App> {
        let mut rt = account_window(RuntimeState::NotJoined { reason: None });
        rt.update(|s, _| {
            s.panes
                .computers
                .account
                .deletion_calls(move |call| match call {
                    Call::Start(Way::Email, Some(_)) => Answer::Started(Ok(Started::Browser {
                        handle: "email-handle".into(),
                        page: None,
                    })),
                    Call::Verify(_, SecondAccount::No) => Answer::HasAccount(ways.clone()),
                    Call::Start(Way::GitHub, None) => device_started("gh"),
                    _ => Answer::Nothing,
                });
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        crate::gate::take_authorized();
        press(&mut rt, Key::Text("i".into()));
        settle(&mut rt, 3);
        let pane = pane_id(&rt);
        click_desktop(&mut rt, "desktop-way-Email");
        settle(&mut rt, 3);
        type_field(
            &mut rt,
            &format!("desktop-{pane}-field-Address"),
            "sample@example.test",
        );
        click_desktop(&mut rt, "desktop-email-send");
        settle(&mut rt, 3);
        rt
    }

    fn email_window(ways: Vec<Way>) -> Runtime<App> {
        let mut rt = email_code_window(ways);
        let pane = pane_id(&rt);
        type_field(&mut rt, &format!("desktop-{pane}-field-Code"), "123456");
        crate::gate::take_authorized();
        click_desktop(&mut rt, "desktop-code-send");
        settle(&mut rt, 3);
        rt
    }

    fn sent(rt: &Runtime<App>) -> Vec<Call> {
        rt.state.panes.computers.account.deletion.sent.clone()
    }

    #[test]
    fn email_code_names_its_address_and_only_send_again_requests_another() {
        let mut rt = email_code_window(Vec::new());
        let pane = pane_id(&rt);
        let prompt = "Enter the code for sample@example.test.";
        assert!(top_of(&rt, prompt).is_some());
        let old = rt.state.panes.computers.account.email_attempt().unwrap();
        type_field(&mut rt, &format!("desktop-{pane}-field-Code"), "123456");
        let before = sent(&rt);
        crate::gate::take_authorized();
        for id in ["desktop-change-address", "desktop-send-again"] {
            let key = format!("computers-{pane}-{id}");
            for _ in 0..24 {
                if has_keyboard(&rt, &key) {
                    break;
                }
                press(&mut rt, Key::Tab);
            }
            assert!(has_keyboard(&rt, &key), "Tab missed {id}");
        }
        press(&mut rt, Key::Enter);
        settle(&mut rt, 3);
        assert_eq!(
            &sent(&rt)[before.len()..],
            &[Call::Start(Way::Email, Some("sample@example.test".into()))]
        );
        assert_eq!(
            crate::gate::take_authorized(),
            [Action::SendAgain(old).operation(&old.to_string()).unwrap()]
        );
        assert!(top_of(&rt, prompt).is_some());
        assert_ne!(rt.state.panes.computers.account.email_attempt(), Some(old));
        assert!(top_of(&rt, "123456").is_none());
        let calls = sent(&rt);
        click_desktop(&mut rt, "desktop-change-address");
        settle(&mut rt, 3);
        assert!(has_keyboard(&rt, &format!("desktop-{pane}-field-Address")));
        assert!(top_of(&rt, "sample@example.test").is_some());
        assert!(rt.state.panes.computers.account.email_attempt().is_none());
        assert_eq!(sent(&rt), calls);
        assert!(crate::gate::take_authorized().is_empty());
    }

    #[test]
    fn an_emailed_code_refused_for_an_existing_account_shows_its_card_and_github_signs_in_ordinarily()
     {
        let mut rt = email_window(vec![Way::GitHub, Way::Passkey]);
        let pane = pane_id(&rt);
        assert!(
            top_of(&rt, TWO_WAYS).is_some(),
            "the card's sentence is shown"
        );
        assert!(button(&rt, SECOND).is_some());
        assert!(button(&rt, "GitHub").is_some() && button(&rt, "Passkey").is_some());
        assert_eq!(
            crate::gate::take_authorized(),
            [Action::Submit(Asks::Code).operation("").unwrap()]
        );
        assert_eq!(
            rt.state.panes.computers.account.joining(None),
            Some(Joining::HasAccount {
                ways: vec![Way::GitHub, Way::Passkey],
                tried: Way::Email,
            })
        );
        assert!(rt.state.panes.computers.account.page.is_none());

        // Tab reaches the quiet second-account button, which has no key cap.
        rt.update(|_, tx| tx.focus(pane_key(pane), false));
        rt.frame(0.);
        let second_key = format!("computers-{pane}-desktop-second-account");
        for _ in 0..20 {
            if has_keyboard(&rt, &second_key) {
                break;
            }
            press(&mut rt, Key::Tab);
        }
        assert!(
            has_keyboard(&rt, &second_key),
            "the second-account button is reached by Tab"
        );

        // Pressing GitHub runs the key-store check and starts an ordinary
        // GitHub sign-in, not a second-account one.
        rt.update(|_, tx| tx.focus(pane_key(pane), false));
        rt.frame(0.);
        let checks_before = rt.state.panes.computers.account.key_store_asked()[0];
        crate::gate::take_authorized();
        click_desktop(&mut rt, "desktop-way-GitHub");
        settle(&mut rt, 3);
        assert_eq!(
            rt.state.panes.computers.account.key_store_asked()[0],
            checks_before + 1,
            "picking a way checks the key store first"
        );
        assert_eq!(
            crate::gate::take_authorized(),
            [Action::Way(Way::GitHub).operation("").unwrap()]
        );
        assert_eq!(
            &sent(&rt)[sent(&rt).len() - 2..],
            [
                Call::Start(Way::GitHub, None),
                Call::Poll(SecondAccount::No),
            ]
        );
        assert!(shows(
            &rt,
            "Copy this code, then enter it on GitHub’s page."
        ));
    }

    #[test]
    fn second_account_for_github_polls_with_the_flag_until_cancel_leaves_no_trace() {
        let mut starts = 0;
        let mut refused_once = false;
        let mut rt = account_window(RuntimeState::NotJoined { reason: None });
        rt.update(|s, _| {
            s.panes
                .computers
                .account
                .deletion_calls(move |call| match call {
                    Call::Start(Way::GitHub, None) => {
                        starts += 1;
                        device_started(&format!("gh-{starts}"))
                    }
                    Call::Poll(SecondAccount::No) if !refused_once => {
                        refused_once = true;
                        Answer::HasAccount(vec![Way::Google, Way::Passkey])
                    }
                    _ => Answer::Nothing,
                });
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        crate::gate::take_authorized();
        press(&mut rt, Key::Text("i".into()));
        settle(&mut rt, 3);
        click_desktop(&mut rt, "desktop-way-GitHub");
        settle(&mut rt, 5);

        let said = "This address already has a CortexKit account. Sign in with Google or a passkey, as you did before.";
        assert!(
            top_of(&rt, said).is_some(),
            "GitHub's poll refusal showed its card"
        );
        assert_eq!(
            sent(&rt),
            [
                Call::Start(Way::GitHub, None),
                Call::Poll(SecondAccount::No),
            ]
        );
        crate::gate::take_authorized();
        click_desktop(&mut rt, "desktop-second-account");
        settle(&mut rt, 5);

        assert_eq!(
            crate::gate::take_authorized(),
            [Action::SecondAccount.operation("GitHub").unwrap()]
        );
        assert_eq!(
            sent(&rt),
            [
                Call::Start(Way::GitHub, None),
                Call::Poll(SecondAccount::No),
                Call::Start(Way::GitHub, None),
                Call::Poll(SecondAccount::Yes),
            ],
            "the second account sign-in polls with second_account set"
        );
        assert!(shows(
            &rt,
            "Copy this code, then enter it on GitHub’s page."
        ));

        // Cancel leaves nothing of the flag behind: the next sign-in's poll
        // does not carry it.
        crate::gate::take_authorized();
        click_desktop(&mut rt, "desktop-signin-cancel");
        settle(&mut rt, 3);
        assert_eq!(
            crate::gate::take_authorized(),
            Vec::new(),
            "cancel sends nothing"
        );
        assert_eq!(
            rt.state.panes.computers.account.joining(None),
            Some(Joining::NotJoined { ended: None })
        );

        press(&mut rt, Key::Text("i".into()));
        settle(&mut rt, 3);
        click_desktop(&mut rt, "desktop-way-GitHub");
        settle(&mut rt, 5);
        assert_eq!(
            sent(&rt).last(),
            Some(&Call::Poll(SecondAccount::No)),
            "after Cancel a sign-in's poll has no second_account flag"
        );
    }

    #[test]
    fn second_account_for_email_uses_the_address_field_and_verifies_with_the_flag() {
        let mut rt = email_window(vec![Way::GitHub]);
        assert!(top_of(&rt, ONE_WAY).is_some());
        crate::gate::take_authorized();

        // Reach the quiet button by Tab and press it with Return.
        let pane = pane_id(&rt);
        let second_key = format!("computers-{pane}-desktop-second-account");
        rt.update(|_, tx| tx.focus(pane_key(pane), false));
        rt.frame(0.);
        for _ in 0..20 {
            if has_keyboard(&rt, &second_key) {
                break;
            }
            press(&mut rt, Key::Tab);
        }
        assert!(has_keyboard(&rt, &second_key));
        press(&mut rt, Key::Enter);
        settle(&mut rt, 3);

        assert_eq!(
            crate::gate::take_authorized(),
            [Action::SecondAccount.operation("Email").unwrap()]
        );
        assert_eq!(
            rt.state.panes.computers.account.joining(None),
            Some(Joining::EmailAddress),
            "an emailed code's second account asks for the address again"
        );

        type_field(
            &mut rt,
            &format!("desktop-{pane}-field-Address"),
            "sample@example.test",
        );
        click_desktop(&mut rt, "desktop-email-send");
        settle(&mut rt, 3);
        type_field(&mut rt, &format!("desktop-{pane}-field-Code"), "654321");
        crate::gate::take_authorized();
        click_desktop(&mut rt, "desktop-code-send");
        settle(&mut rt, 3);

        assert_eq!(
            sent(&rt).last(),
            Some(&Call::Verify("654321".into(), SecondAccount::Yes)),
            "the finishing verify carries second_account true"
        );
        assert_eq!(
            crate::gate::take_authorized(),
            [Action::Submit(Asks::Code).operation("").unwrap()]
        );
    }

    #[test]
    fn second_account_flag_is_gone_after_a_failure_and_try_again() {
        let mut starts = 0;
        let mut rt = account_window(RuntimeState::NotJoined { reason: None });
        rt.update(|s, _| {
            s.panes
                .computers
                .account
                .deletion_calls(move |call| match call {
                    Call::Start(Way::GitHub, None) => {
                        starts += 1;
                        if starts == 2 {
                            Answer::Started(Err(
                            "The sign-in provider had a problem. Try again, or choose another way."
                                .into(),
                        ))
                        } else {
                            device_started(&format!("gh-{starts}"))
                        }
                    }
                    Call::Poll(_) if starts == 1 => Answer::HasAccount(vec![Way::Passkey]),
                    _ => Answer::Nothing,
                });
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        crate::gate::take_authorized();
        press(&mut rt, Key::Text("i".into()));
        settle(&mut rt, 3);
        click_desktop(&mut rt, "desktop-way-GitHub");
        settle(&mut rt, 5);
        assert!(top_of(&rt, SECOND).is_some());

        click_desktop(&mut rt, "desktop-second-account");
        settle(&mut rt, 5);
        assert!(
            top_of(
                &rt,
                "The sign-in provider had a problem. Try again, or choose another way."
            )
            .is_some(),
            "a failed second-account start shows as a failure"
        );

        // Try again -> ways -> GitHub: an ordinary sign-in without the flag.
        click_desktop(&mut rt, "desktop-join-again");
        settle(&mut rt, 3);
        click_desktop(&mut rt, "desktop-way-GitHub");
        settle(&mut rt, 5);
        assert_eq!(
            sent(&rt).last(),
            Some(&Call::Poll(SecondAccount::No)),
            "after a failure the flag is gone"
        );
    }

    #[test]
    fn a_way_picked_from_the_refusal_card_still_adds_this_computer_too() {
        let mut rt = email_window(vec![Way::GitHub]);
        rt.update(|s, _| {
            s.panes.computers.add_here = crate::source::account_login::Driver::pictured(
                Some(alfonso_core::account_login::Standing::NotIn),
                None,
            );
        });
        settle(&mut rt, 3);
        assert!(
            top_of(
                &rt,
                alfonso_core::panes::computers::add_here::with_sign_in::JOINS_TOO
            )
            .is_some(),
            "the card says this computer joins too"
        );

        crate::gate::take_authorized();
        click_desktop(&mut rt, "desktop-way-GitHub");
        settle(&mut rt, 5);
        let passed = crate::gate::take_authorized();
        assert_eq!(passed.len(), 1, "{passed:?}");
        assert_eq!(passed[0].kind, "account.sign_in");
        assert_eq!(passed[0].target, "GitHub");
        assert_eq!(passed[0].choice, "account.sign_in_and_add_computer");
        assert!(rt.state.panes.computers.account.for_computer_too());
    }
}

/// A computer that said it takes no apps from this one isn't offered: the
/// press would only be refused. Its row says what changes that.
#[test]
fn a_computer_that_takes_no_apps_says_so_before_the_press() {
    let mut rt = window_of((1280., 900.));
    rt.update(|s, _| super::desktop::scenes::moved_to_birch(s));
    settle(&mut rt, 3);
    assert!(labelled(&rt, "Pair this app").is_some());
    let said = |rt: &mut Runtime<App>, takes: Option<Vec<String>>| {
        rt.update(|s, _| {
            let inventory = s.data.computers.inventory.as_mut().unwrap();
            for device in &mut inventory.devices {
                device.lets_us_add = takes.clone();
            }
        });
        settle(rt, 3);
    };
    said(&mut rt, Some(vec!["phone".into()]));
    assert!(labelled(&rt, "Pair this app").is_none());
    let how = rt.elements().into_iter().any(|e| {
        !e.exiting
            && e.text.is_some_and(|text| {
                text.starts_with("This app isn’t paired with Birch")
                    && text.contains("Birch doesn’t let ")
                    && text.contains("On Birch, turn on “Add desktop apps” for ")
            })
    });
    assert!(how, "the row says what to change, and where");
    said(&mut rt, Some(vec!["phone".into(), "app".into()]));
    assert!(labelled(&rt, "Pair this app").is_some());
    said(&mut rt, None);
    assert!(labelled(&rt, "Pair this app").is_some(), "not known");
}

/// Whoever comes from the chat of a Fonso that moved to that computer finds
/// what this app needs right under the row's head, over everything else.
#[test]
fn what_this_app_needs_stands_first_in_a_paired_computers_row() {
    for size in [(1280., 900.), (1000., 760.)] {
        let mut rt = window_of(size);
        rt.update(|s, _| super::desktop::scenes::moved_to_birch(s));
        settle(&mut rt, 3);
        let elements = rt.elements();
        let at = |words: &str| {
            let found = elements
                .iter()
                .find(|e| !e.exiting && e.text.as_deref() == Some(words));
            found.unwrap_or_else(|| panic!("{words:?} is drawn")).rect
        };
        let needs =
            at("This app isn’t paired with Birch, so it can’t show its chats and approvals.");
        let button = at("Pair this app");
        let middle = |[_, y, _, h]: [f32; 4]| y + h / 2.;
        assert!((middle(needs) - middle(button)).abs() < 1., "one line");
        let (head, next) = (at("Birch"), at("Add a phone or app to Birch"));
        assert!(needs[1] >= head[1] + head[3]);
        assert!(next[1] >= needs[1] + needs[3]);
        let unpair = at("Unpair…");
        assert_eq!(unpair[1], next[1]);
        // An app that can be paired is in the account already.
        assert!(top_of(&rt, "Join your account").is_none());
    }
}
