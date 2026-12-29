//! One sign-in or new key at a time across the whole app, and what Flows
//! reads and follows beside the other places that use the vault.

use alfonso_core::connect::Need;
use alfonso_core::sign_ins::state::{ConnectMethod, Owner, PanelPhase};
use alfonso_core::wire::login::create::KeyText;
use tokio::sync::oneshot::error::TryRecvError;

use super::*;
use crate::panes::sign_ins::connect::{self as cards, samples};
use crate::screen_tests::window_draws::{in_window, two_windows};

/// The buttons a window draws, and whether each can be pressed.
fn buttons_of(elements: &[ElementInfo]) -> Vec<(String, bool)> {
    elements
        .iter()
        .filter(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with("flow-key-add-"))
        })
        .map(|e| (e.label.clone().unwrap(), !e.disabled))
        .collect()
}

fn in_b(rig: &mut Rig, b: &str) -> Vec<ElementInfo> {
    rig.rt
        .with_window(b, |window| {
            settle(window, 3);
            window.elements()
        })
        .expect("the second window is open")
}

/// Two windows on the same flow, each of which asked the vault who it is.
fn two(reply: &Value) -> (Rig, String) {
    let (rt, b) = two_windows();
    let mut rig = Rig::over(rt, reply, Some(1), &["connect-ref-bound/v1"]);
    in_window(&mut rig.rt, &b, |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        s.open_view_keyed("Flows", tx);
    });
    in_b(&mut rig, &b);
    let homes = ROUTE.with_borrow(|route| route.homes.clone());
    assert_eq!(homes.len(), 2, "one read for each window");
    assert_ne!(homes[0].0, homes[1].0);
    // The second window's answer comes first, and is no word for the first.
    rig.answer_home(&home("confirm"));
    rig.answer_catalog(&providers("automatic"));
    rig.answer_services(&described());
    assert_eq!(rig.lines(), [OPENAI]);
    assert_eq!(rig.buttons(), []);
    let of_b = (format!("Add key for {OPENAI}"), true);
    assert_eq!(buttons_of(&in_b(&mut rig, &b)), [of_b]);
    let body = serde_json::to_vec(&home("confirm")).unwrap();
    rig.land(Arrival::Home(homes[0].0, homes[0].1, Ok(body)));
    rig.assert_ready();
    rig.asked();
    (rig, b)
}

/// While one window's form is open, the same key's button in another window
/// is disabled; it comes back when the form ends, and the form never shows
/// there.
#[test]
fn another_windows_button_waits_for_the_form() {
    let (mut rig, b) = two(&asks("overview-first-waiting"));
    let label = format!("Add key for {OPENAI}");
    rig.typed();
    let drawn = in_b(&mut rig, &b);
    assert_eq!(buttons_of(&drawn), [(label.clone(), false)]);
    assert!(
        drawn.iter().all(|e| e.key.as_deref() != Some(draw::FIELD)),
        "the form is the first window's"
    );
    rig.press(draw::SAVE);
    assert_eq!(rig.sent_one(), complete());
    rig.ends("done_without_notes");
    assert!(!rig.is_open());
    assert_eq!(buttons_of(&in_b(&mut rig, &b)), [(label, true)]);
    assert_eq!(rig.asked(), [""; 0]);

    // Picking another flow there changes what this window shows too.
    let (mut rig, b) = two(&beside_another(&asks("overview-first-waiting")));
    rig.typed();
    in_window(&mut rig.rt, &b, |s, tx| {
        super::super::row_selected(s, "another-flow", tx);
        rules::pick(&mut s.data.flows, "another-flow".into());
    });
    settle(&mut rig.rt, 3);
    assert!(!rig.is_open());
}

fn need(provider: &str) -> Need {
    Need {
        provider: provider.into(),
        connect_ref: "install-card:01".into(),
        resource: None,
    }
}

/// Runs a press of another place, such as an approval card, on the vault.
fn elsewhere(rig: &mut Rig, act: impl FnOnce(&mut State, Input<'_>) -> Option<Effect>) {
    rig.later();
    rig.rt.update(|s, tx| {
        actions::with_input(s, Press::Direct, tx, act);
    });
    settle(&mut rig.rt, 3);
}

/// A sign-in or a key's creation another place holds disables the button
/// and an open form's own submit until it ends. Neither side's answers are
/// taken for the other's.
#[test]
fn what_another_place_holds_disables_the_button_and_the_submit() {
    let label = format!("Add key for {OPENAI}");
    for signs_in in [true, false] {
        for form_open in [false, true] {
            let what = format!("signs in: {signs_in}, form open: {form_open}");
            let mut rig = Rig::ready(&asks("overview-first-waiting"), "ask");
            rig.rt.update(|s, _| drop(s.panes.sign_ins.vault.open()));
            if form_open {
                rig.open();
                assert_eq!(rig.sent(), [Value::Null; 0], "the media question");
            }
            elsewhere(&mut rig, |state, input| {
                if signs_in {
                    let how = ConnectMethod::AddKey { media: None };
                    state
                        .vault
                        .start_connect(&need("openai"), "OpenAI", how, input)
                } else {
                    state.vault.create_fields(
                        "appstoreconnect",
                        "install-card:01",
                        "",
                        Vec::new(),
                        false,
                        || vec![("issuer_id".into(), KeyText::new("other".into()))],
                        input,
                    )
                }
            });
            assert_eq!(rig.sent().len(), 1, "{what}: the other place's own write");
            let continues = Of::Flow(1).continue_key();
            if form_open {
                let mut drawn = rig.elements().into_iter();
                let button = drawn.find(|e| e.key.as_deref() == Some(continues.as_str()));
                assert!(button.unwrap().disabled, "{what}");
                rig.press(&continues);
            } else {
                assert_eq!(rig.buttons(), [(label.clone(), false)], "{what}");
                assert_eq!(
                    rig.shows(alfonso_core::sign_ins::words::ANOTHER_OPEN),
                    signs_in,
                    "{what}"
                );
                let button = rig.button(0);
                rig.click(button);
            }
            assert_eq!(rig.sent(), [Value::Null; 0], "{what}");
            assert_eq!(rig.is_open(), form_open, "{what}");

            // It ends, and its answer is its own.
            if signs_in {
                rig.vault_opens();
                assert!(matches!(
                    rig.rt.state.panes.sign_ins.vault.panel().unwrap().phase(),
                    PanelPhase::Live(_)
                ));
                rig.ends("done_without_notes");
                assert!(rig.rt.state.panes.sign_ins.vault.panel().is_none());
            } else {
                rig.reply_with(&created("create"));
                let owner = Owner::Card {
                    provider: "appstoreconnect",
                    connect_ref: "install-card:01",
                };
                let vault = &rig.rt.state.panes.sign_ins.vault;
                assert!(vault.creation_of(owner).is_none());
            }
            assert_eq!(rig.is_open(), form_open, "{what}");
            if form_open {
                rig.press(&continues);
            } else {
                assert_eq!(rig.buttons(), [(label.clone(), true)], "{what}");
                rig.open();
                rig.press(&continues);
            }
            assert_eq!(rig.sent_one(), start(REF, Some(false)), "{what}");
        }
    }
}

/// An approval card's own Add key… is disabled while a form in Flows holds
/// the vault's one sign-in, sends nothing, and comes back when it ends.
#[test]
fn an_approval_cards_button_waits_for_the_form() {
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
    rig.typed();
    rig.rt.update(|s, _| {
        route::open_for_test(s);
        drop(s.panes.sign_ins.vault.open());
        s.panes.sign_ins.connect.sent = Some(Vec::new());
        let card = samples::flow_card_under(&["openai"], "install-card:01", EARLIER + 60_000);
        crate::panes::ask_dialog::connect_scenes::install(s, card);
        // The card opens over the page the form is on.
        s.show_view_keyed("Flows");
    });
    settle(&mut rig.rt, 3);
    let mut asked = Vec::new();
    rig.rt.update(|s, _| asked = cards::describes_for_test(s));
    let body = serde_json::to_vec(&described()).unwrap();
    rig.land(Arrival::Describe(asked[0].id, Ok(body)));
    let key = cards::button_key(&need("openai"));
    let enabled = |rig: &Rig| {
        let button = rig
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key.as_str()));
        !button.expect("the card has its button").disabled
    };
    assert!(!enabled(&rig));
    rig.press(&key);
    assert_eq!(rig.sent(), [Value::Null; 0]);
    assert!(rig.is_open(), "nothing displaced the form");
    rig.ends("expired");
    assert!(enabled(&rig));
}

/// What Sign-ins & keys reads when these tests open it. They open its route
/// before the window is known to show the list, so the poll reads the list once
/// more, as it does for a window that comes back to a list still being watched.
const PLACES_READS: [&str; 3] = ["connectors.list", "login.providers", "connectors.list"];

/// Sign-ins & keys opened and closed in another window meanwhile reads and
/// watches its list for itself alone. The form's session is followed right
/// through, and Flows never asks for the list.
#[test]
fn sign_ins_opened_and_closed_elsewhere_changes_nothing_for_the_form() {
    let (mut rig, b) = two(&asks("overview-first-waiting"));
    rig.typed();
    let mut followed = None;
    rig.rt
        .update(|s, _| followed = Some(route::follow_session_for_test(s)));
    let mut followed = followed.unwrap();
    in_window(&mut rig.rt, &b, |s, tx| {
        s.open_view_keyed(crate::panes::sign_ins::TITLE, tx);
        route::open_for_test(s);
        for effect in s.panes.sign_ins.vault.open() {
            actions::emit(s, Some(effect), tx);
        }
    });
    settle(&mut rig.rt, 3);
    assert_eq!(rig.asked(), PLACES_READS, "the place's own reads");
    assert_eq!(ROUTE.with_borrow(|route| route.lists_watched), 1);
    in_window(&mut rig.rt, &b, |s, tx| {
        s.press_view("Focus", tx);
    });
    settle(&mut rig.rt, 3);
    assert!(!route::is_open(&rig.rt.state), "the place closed");
    assert_eq!(followed.try_recv(), Err(TryRecvError::Empty));
    assert!(rig.is_open());
    assert_eq!(rig.focused().as_deref(), Some(draw::FIELD));
    rig.key(Key::Enter);
    assert_eq!(rig.sent_one(), complete(), "what was typed is still there");
    rig.ends("done_without_notes");
    assert!(!rig.is_open());
    assert_eq!(followed.try_recv(), Err(TryRecvError::Closed));
    assert_eq!(rig.asked(), [""; 0]);
    assert_eq!(ROUTE.with_borrow(|route| route.lists_watched), 1);
    rig.assert_ready();
}

/// While a form asks for a name it keeps the key and holds no sign-in, so
/// another place can make one of its own. That one clears what was typed
/// for itself and nothing of the form's, and the form goes on where it was.
#[test]
fn a_kept_key_outlives_another_places_sign_in() {
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
    rig.rt.update(|s, _| drop(s.panes.sign_ins.vault.open()));
    rig.taken();
    let kept = rig.form();
    elsewhere(&mut rig, |state, input| {
        let how = ConnectMethod::AddKey { media: None };
        state
            .vault
            .start_connect(&need("openai"), "OpenAI", how, input)
    });
    assert_eq!(rig.sent().len(), 1, "the other place's own start");
    assert!(rig.disabled(draw::CONTINUE));
    rig.key(Key::Enter);
    rig.press(draw::CONTINUE);
    assert_eq!(rig.sent(), [Value::Null; 0], "one at a time");
    rig.vault_opens();
    rig.rt.update(|s, _| {
        let id = s.panes.sign_ins.vault.panel().unwrap().id();
        s.panes.sign_ins.secret.editor(id).text = "its-own".into();
    });
    rig.ends("done_without_notes");
    assert!(rig.rt.state.panes.sign_ins.vault.panel().is_none());
    assert!(rig.rt.state.panes.sign_ins.secret.empty());
    assert_eq!(rig.form(), kept, "nothing of the form changed");
    rig.press(draw::CONTINUE);
    assert_eq!(rig.sent().len(), 1);
    rig.vault_opens();
    rig.press(draw::SAVE);
    assert_eq!(rig.sent_one(), complete(), "the key was kept");
}

/// Every other missing key's button waits as long as a form is open, at
/// each of its steps, and comes back when it closes.
#[test]
fn a_second_rows_button_waits_through_every_step() {
    let two = asking_for(&[|_| {}, |asked| asked["name"] = "openai-second".into()]);
    let second = format!("Add key for {OPENAI} · openai-second");
    let mut rig = Rig::ready(&two, "automatic");
    let waits = |rig: &mut Rig, step: &str| {
        assert_eq!(rig.buttons(), [(second.clone(), false)], "{step}");
        let button = rig.button(0);
        rig.click(button);
        assert_eq!(rig.sent(), [Value::Null; 0], "{step}");
        assert_eq!(rig.opening(), 1, "{step}: nothing displaced the form");
    };
    rig.typed();
    waits(&mut rig, "the key");
    rig.press(draw::SAVE);
    assert_eq!(rig.sent_one(), complete());
    waits(&mut rig, "the save");
    rig.ends("exists");
    waits(&mut rig, "the name");
    rig.answer_list(Ok(super::named::list()));
    rig.press(draw::CONTINUE);
    assert_eq!(rig.sent().len(), 1);
    rig.reply_with(&vault_reply(&["login_refusals", "login_session_limit"]));
    waits(&mut rig, "too many sign-ins");
    rig.press(draw::RETRY);
    assert_eq!(rig.sent().len(), 1);
    rig.reply_with(&bound::reply("login.start"));
    waits(&mut rig, "the final page");
    rig.press(draw::LEAVE);
    assert_eq!(
        rig.buttons(),
        [(format!("Add key for {OPENAI}"), true), (second, true)]
    );
}

/// A form that asks for a name reads the vault's list once for itself.
/// Sign-ins & keys opened and closed in another window meanwhile reads and
/// watches its own, and changes nothing for the form, whichever way the
/// form then ends.
#[test]
fn the_list_is_read_once_for_a_name_whatever_sign_ins_does() {
    let own = || {
        ROUTE.with_borrow(|route| {
            let reads = route.reads.iter();
            reads.filter(|read| read.kind == ReadKind::KeyIds).count()
        })
    };
    for ending in ["done_without_notes", "key_rejected", "cancel"] {
        let (mut rig, b) = two(&asks("overview-first-waiting"));
        rig.taken();
        assert_eq!(own(), 1, "{ending}");
        assert_eq!(rig.asked(), ["connectors.list"], "{ending}");
        let kept = rig.form();
        in_window(&mut rig.rt, &b, |s, tx| {
            s.open_view_keyed(crate::panes::sign_ins::TITLE, tx);
            route::open_for_test(s);
            for effect in s.panes.sign_ins.vault.open() {
                actions::emit(s, Some(effect), tx);
            }
        });
        settle(&mut rig.rt, 3);
        assert_eq!(own(), 0, "{ending}");
        assert_eq!(rig.asked(), PLACES_READS, "{ending}: the place's own reads");
        in_window(&mut rig.rt, &b, |s, tx| {
            s.press_view("Focus", tx);
        });
        settle(&mut rig.rt, 3);
        assert!(!route::is_open(&rig.rt.state), "{ending}: the place closed");
        assert_eq!(rig.form(), kept, "{ending}");
        rig.press(draw::CONTINUE);
        assert_eq!(rig.sent().len(), 1, "{ending}");
        rig.vault_opens();
        if ending == "cancel" {
            rig.press(draw::LEAVE);
            assert_eq!(rig.sent(), [cancel()]);
            rig.reply_with(&vault_reply(&["login.cancel"]));
        } else {
            rig.press(draw::SAVE);
            assert_eq!(rig.sent_one(), complete(), "{ending}: the key was kept");
            rig.reply_with(&vault_reply(&["login.complete"]));
            rig.ends(ending);
        }
        assert_eq!(rig.asked(), [""; 0], "{ending}: no list for Flows");
        assert_eq!(ROUTE.with_borrow(|route| route.lists_watched), 1);
    }
}
