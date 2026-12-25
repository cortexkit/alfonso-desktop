//! What a press on Add key… and on its form sends, one press at a time, and
//! where the keyboard is meanwhile.

use super::*;

const LEAVE: &str = draw::LEAVE;

/// A single key: one start on the press, one complete on Save, and Done
/// closes the form with no word of its own. Only the overview takes the
/// line and its button away.
#[test]
fn a_single_key_is_one_start_and_one_complete() {
    let reply = asks("overview-first-waiting");
    let mut rig = Rig::ready(&reply, "automatic");
    let line = rig.button(0);
    rig.open();
    assert_eq!(rig.sent_one(), start(REF, None), "on the press itself");
    assert_eq!(
        rig.buttons(),
        [],
        "the form's own buttons stand in for the line's"
    );
    let title = format!("A new key for {OPENAI}");
    assert_eq!(rig.form().unwrap()[0], title);
    let form = rect_of(&rig.rt, "flow-key-form-1").unwrap();
    assert!(
        form[1] >= line[1] && form[1] <= line[1] + line[3] + 12.,
        "directly under its line: {form:?} {line:?}"
    );
    assert_eq!(rig.focused().as_deref(), Some(draw::FIELD));

    // Nothing typed before the vault's step is open is kept.
    rig.type_text("early");
    rig.vault_opens();
    assert_eq!(rig.focused().as_deref(), Some(draw::FIELD));
    rig.key(Key::Enter);
    assert_eq!(rig.sent(), [Value::Null; 0], "there is no key to save");
    rig.type_text(KEY);
    assert!(
        rig.elements().iter().all(|e| {
            [&e.text, &e.label, &e.key]
                .into_iter()
                .flatten()
                .all(|words| !words.contains(KEY))
        }),
        "the key is never drawn or spoken"
    );
    rig.key(Key::Enter);
    assert_eq!(rig.sent_one(), complete(), "whole, and once");
    rig.key(Key::Enter);
    rig.reply_with(&vault_reply(&["login.complete"]));
    assert!(rig.is_open(), "the acknowledgment decides nothing");
    rig.ends("done_without_notes");
    assert!(!rig.is_open());
    rig.assert_ready();
    assert!(!rig.shows("Saved."), "no new words");
    assert_eq!(rig.sent(), [Value::Null; 0]);
    let button = draw::button_key(rig.pane(), &shown_key(&rig));
    assert_eq!(rig.focused(), Some(button), "the keyboard is back");

    let mut without = reply.clone();
    without["flows"][0]["connect_needed"] = json!([]);
    rig.now_reads(&without);
    assert_eq!(rig.lines(), [""; 0]);
    assert_eq!(rig.asked(), [""; 0], "and nothing was read for any of it");
}

fn shown_key(rig: &Rig) -> KeyNeeded {
    let s = &rig.rt.state;
    let window = s.windows.first_id();
    crate::panes::flow_details::keys_shown(s, window, s.app_clock_ms()).remove(0)
}

/// Where the vault asks about voice and media, the press sends nothing and
/// Continue sends the one start with the answer.
#[test]
fn the_media_question_comes_before_the_start() {
    for turned_on in [false, true] {
        let mut rig = Rig::ready(&asks("overview-first-waiting"), "ask");
        rig.open();
        assert_eq!(rig.sent(), [Value::Null; 0]);
        let of = Of::Flow(1);
        assert_eq!(rig.focused(), Some(of.media_key()));
        if turned_on {
            rig.press(&of.media_key());
        }
        rig.press(&of.continue_key());
        assert_eq!(rig.sent_one(), start(REF, Some(turned_on)));
        assert_eq!(rig.focused().as_deref(), Some(draw::FIELD));
        rig.vault_opens();
        rig.type_text(KEY);
        rig.press(draw::SAVE);
        assert_eq!(rig.sent_one(), complete());
    }
}

/// Fills in the recorded form of three values. The file is made up.
pub(super) fn fill(rig: &mut Rig) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target/scratch/flow-key")
        .join(format!("{:?}", std::thread::current().id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("key.p8");
    std::fs::write(&file, KEY).unwrap();
    let of = Of::Flow(rig.opening());
    for (at, value) in [(0, "issuer"), (1, "id")] {
        rig.press(&of.field_key(at));
        rig.type_text(value);
    }
    rig.press(&of.field_key(2));
    assert!(rig.rt.file_dialog().is_some());
    rig.rt.resolve_file_dialog(Some(file)).unwrap();
    settle(&mut rig.rt, 3);
}

/// The create of the values [`fill`] typed, under `name`.
pub(super) fn create(name: Option<&str>) -> Value {
    let mut body = json!({"method": "key.create", "params": {
        "provider": "appstoreconnect",
        "fields": {"issuer_id": "issuer", "key_id": "id", "private_key": KEY},
        "connect_ref": REF,
    }});
    if let Some(name) = name {
        body["params"]["label"] = name.into();
    }
    body
}

/// Several values: the press opens the form and sends nothing, and Add key
/// sends one create, with the connection's own name nowhere in it.
#[test]
fn a_key_of_several_values_is_one_create() {
    for name in [None, Some("work")] {
        let mut rig = Rig::ready(&asking(for_app_store), "automatic");
        assert_eq!(rig.lines(), ["App Store Connect · store"]);
        rig.open();
        let of = Of::Flow(1);
        assert_eq!(rig.focused(), Some(of.field_key(0)));
        assert!(rig.shows("Private key (.p8)"));
        rig.press(&of.add_key());
        assert_eq!(rig.sent(), [Value::Null; 0], "nothing is typed yet");
        fill(&mut rig);
        if let Some(name) = name {
            rig.press(&of.label_key());
            rig.type_text(name);
        }
        rig.press(&of.add_key());
        assert_eq!(rig.sent_one(), create(name));
        rig.press(&of.add_key());
        assert_eq!(rig.sent(), [Value::Null; 0], "once");
        rig.reply_with(&created("create"));
        assert!(!rig.is_open());
        assert_eq!(rig.lines(), ["App Store Connect · store"]);
        assert_eq!(rig.buttons().len(), 1);
        assert_eq!(rig.asked(), [""; 0], "no list is read again for Flows");
    }
}

/// Cancel and Esc close the form at every step before a save, wherever in
/// it the keyboard is. An open step is cancelled at the vault, one the vault
/// never opened isn't, and the button has the keyboard again.
#[test]
fn cancel_and_esc_close_the_form_and_give_the_keyboard_back() {
    let single = asks("overview-first-waiting");
    let store = asking(for_app_store);
    let of = Of::Flow(1);
    let cases: [(&str, &Value, &str, String); 4] = [
        ("open", &single, "automatic", LEAVE.into()),
        ("starting", &single, "automatic", LEAVE.into()),
        ("media", &single, "ask", of.cancel_key()),
        ("values", &store, "automatic", of.cancel_key()),
    ];
    for (step, reply, catalog, button) in cases {
        for by in ["cancel", "esc", "esc on the button", "esc on the pane"] {
            let what = format!("{step}, {by}");
            let mut rig = Rig::ready(reply, catalog);
            rig.open();
            let started = rig.sent().len();
            assert_eq!(started, usize::from(matches!(step, "open" | "starting")));
            if step == "open" {
                rig.vault_opens();
                rig.type_text(KEY);
            }
            let pane = rig.pane();
            match by {
                "cancel" => rig.press(&button),
                "esc" => rig.key(Key::Escape),
                "esc on the button" => {
                    let button = button.clone();
                    rig.rt.update(|_, tx| tx.focus(button, true));
                    settle(&mut rig.rt, 2);
                    rig.key(Key::Escape);
                }
                _ => {
                    rig.rt.update(|_, tx| tx.focus(pane_key(pane), true));
                    settle(&mut rig.rt, 2);
                    rig.key(Key::Escape);
                }
            }
            assert!(!rig.is_open(), "{what}");
            let sent = rig.sent();
            if step == "open" {
                assert_eq!(sent, [cancel()], "{what}");
            } else {
                assert_eq!(sent, [Value::Null; 0], "{what}");
            }
            assert_eq!(
                rig.focused(),
                Some(draw::button_key(pane, &shown_key(&rig))),
                "{what}"
            );
            if step == "starting" {
                rig.vault_opens();
                assert!(!rig.is_open(), "{what}: a late answer opens nothing");
                assert_eq!(rig.sent(), [Value::Null; 0], "{what}");
            }
        }
    }
}

/// The keyboard goes to the details when the button isn't there to take it.
#[test]
fn the_keyboard_goes_to_the_details_when_the_button_is_gone() {
    let reply = asks("overview-first-waiting");
    let mut rig = Rig::ready(&reply, "automatic");
    rig.saved();
    let mut without = reply.clone();
    without["flows"][0]["connect_needed"] = json!([]);
    rig.now_reads(&without);
    assert!(rig.is_open(), "a save is unanswered");
    rig.key(Key::Escape);
    assert!(!rig.is_open());
    assert_eq!(rig.focused(), Some(pane_key(rig.pane())));
    assert_eq!(
        rig.sent(),
        [Value::Null; 0],
        "a save is let go, not cancelled"
    );
}

/// Tab goes from the details into the first button, through the form, and
/// past either end to the pane it always went to.
#[test]
fn tab_moves_through_the_buttons_and_the_form_both_ways() {
    let panes = |rig: &Rig| {
        rig.rt
            .state
            .view_of(FIRST)
            .root
            .panes()
            .into_iter()
            .map(|(pane, _)| pane_key(pane))
            .collect::<Vec<_>>()
    };
    let focus = |rig: &mut Rig, key: String| {
        rig.rt.update(|_, tx| tx.focus(key, true));
        settle(&mut rig.rt, 2);
    };

    // A flow that asks for no key: Tab leaves its details at once.
    let mut without = asks("overview-first-waiting");
    without["flows"][0]["connect_needed"] = json!([]);
    for reply in [&without, &asks("overview-first-waiting")] {
        let mut rig = Rig::waiting(reply);
        let [list, details] = &panes(&rig)[..] else {
            panic!("a list beside its details");
        };
        for (press, back) in [(false, false), (true, true)] {
            focus(&mut rig, details.clone());
            if press {
                rig.shift_tab();
            } else {
                rig.key(Key::Tab);
            }
            assert_eq!(rig.focused().as_ref(), Some(list), "back: {back}");
        }
    }

    // Two buttons, in order.
    let mut rig = Rig::ready(&asking_for(&[|_| {}, |_| {}]), "automatic");
    let [list, details] = &panes(&rig)[..] else {
        panic!("a list beside its details");
    };
    let keys = {
        let s = &rig.rt.state;
        crate::panes::flow_details::keys_shown(s, s.windows.first_id(), s.app_clock_ms())
    };
    let pane = rig.pane();
    let [first, second] = [0, 1].map(|at| draw::button_key(pane, &keys[at]));
    focus(&mut rig, details.clone());
    for next in [&first, &second, list] {
        rig.key(Key::Tab);
        assert_eq!(rig.focused().as_ref(), Some(next));
    }
    focus(&mut rig, second);
    for next in [&first, list] {
        rig.shift_tab();
        assert_eq!(rig.focused().as_ref(), Some(next));
    }

    // Return on the button opens the form, whose fields Tab moves through.
    let mut rig = Rig::ready(&asking(for_app_store), "automatic");
    focus(&mut rig, details.clone());
    rig.key(Key::Tab);
    rig.key(Key::Enter);
    let of = Of::Flow(1);
    let empty = [
        of.field_key(0),
        of.field_key(1),
        of.field_key(2),
        of.label_key(),
        of.cancel_key(),
    ];
    assert_eq!(rig.focused().as_ref(), Some(&empty[0]));
    for next in empty[1..].iter().chain([list]) {
        rig.key(Key::Tab);
        assert_eq!(rig.focused().as_ref(), Some(next));
    }
    fill(&mut rig);
    focus(&mut rig, of.cancel_key());
    rig.key(Key::Tab);
    assert_eq!(rig.focused(), Some(of.add_key()));
    for next in empty.iter().rev().chain([list]) {
        rig.shift_tab();
        assert_eq!(rig.focused().as_ref(), Some(next));
    }
    focus(&mut rig, of.add_key());
    rig.key(Key::Enter);
    assert_eq!(rig.sent_one(), create(None), "Return presses Add key");

    // A single key's step.
    let mut rig = Rig::ready(&asks("overview-first-waiting"), "automatic");
    rig.typed();
    for next in [LEAVE, draw::SAVE, list] {
        rig.key(Key::Tab);
        assert_eq!(rig.focused().as_deref(), Some(next));
    }
}

/// Picking another flow, or leaving the page, closes the form and cancels
/// its open step by that press; the pane going any other way closes it and
/// sends nothing.
#[test]
fn another_flow_or_a_closed_pane_closes_the_form() {
    let two = beside_another(&asks("overview-first-waiting"));
    type Leave = fn(&mut Rig);
    let ways: [(&str, Leave, bool); 5] = [
        (
            "another flow",
            |rig| {
                let panes = rig.rt.state.view_of(FIRST).root.panes();
                let list = panes
                    .into_iter()
                    .find(|(_, kind)| *kind == Component::Flows)
                    .unwrap()
                    .0;
                rig.press(&format!("flow-{list}-another-flow"));
            },
            true,
        ),
        (
            "another page",
            |rig| {
                rig.later();
                rig.press("place-Computers");
            },
            true,
        ),
        (
            "the pane closed",
            |rig| {
                let list = rig.rt.state.view_of(FIRST).root.panes()[0].0;
                rig.rt.update(|s, _| {
                    s.set_shown_root(alfonso_core::views::Node::pane(list, Component::Flows));
                });
            },
            false,
        ),
        (
            "the templates",
            |rig| {
                rig.rt
                    .update(|s, _| s.data.flows.tab = flows::Tab::Templates);
            },
            false,
        ),
        (
            "the window closed",
            |rig| {
                rig.rt.update(super::super::window_closed);
            },
            false,
        ),
    ];
    for (what, leave, cancels) in ways {
        let mut rig = Rig::ready(&two, "automatic");
        rig.rt
            .update(|s, _| *s.windows.first_mut().rail_open = true);
        settle(&mut rig.rt, 3);
        rig.typed();
        leave(&mut rig);
        settle(&mut rig.rt, 3);
        assert!(!rig.is_open(), "{what}");
        let expected: &[Value] = if cancels { &[cancel()] } else { &[] };
        assert_eq!(rig.sent(), expected, "{what}");
    }
}
