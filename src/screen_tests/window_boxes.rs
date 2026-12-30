//! Each window edits a chat's shared message through editors of its own.
//! Two windows show the same words, and an edit in one reaches the other's
//! words before it next draws; the caret, the undo and an unfinished
//! input-method composition of each window stay that window's.

use rune::{ElementInfo, Ime, Key, KeyEvent, Mods, Runtime, TextEdit};

use super::settle;
use super::window_draws::{in_window, two_windows};
use crate::chat::composer::words_key;
use crate::state::App;

/// The main window, as a handler running in a headless main window names
/// it.
const A: Option<&str> = None;

/// The one chat pane of the page both windows show.
const PANE: u64 = 2;

/// Two windows on one page that shows the first Alfonso's chat alone, each
/// drawn once. Returns the runtime, the second window's key and the
/// Alfonso.
fn one_chat_in_both() -> (Runtime<App>, String, String) {
    let (mut rt, b) = two_windows();
    let agent = crate::rail::order(&rt.state.model, None)[0].id.clone();
    let shown = agent.clone();
    rt.update(move |s, _| s.show_alone(shown));
    let page = rt.state.windows.get(A).pages.shown.clone();
    in_window(&mut rt, &b, move |s, tx| s.open_view(&page, tx));
    settle(&mut rt, 3);
    draw_b(&mut rt, &b);
    assert!(
        rt.state.composer(&agent).is_some(),
        "the sample's first Fonso has a message box"
    );
    (rt, b, agent)
}

/// What the second window draws once it has settled.
fn draw_b(rt: &mut Runtime<App>, b: &str) -> Vec<ElementInfo> {
    rt.with_window(b, |window| {
        settle(window, 3);
        window.elements()
    })
    .expect("the second window is open")
}

/// Typed text, as a key press brings it.
fn text(words: &str) -> KeyEvent {
    KeyEvent {
        key: Key::Text(words.into()),
        mods: Mods::default(),
    }
}

/// Gives the message box of `window` the keyboard and types `words` there.
fn type_in(rt: &mut Runtime<App>, window: Option<&str>, agent: &str, words: &str) {
    let field = words_key(PANE, agent);
    let act = |rt: &mut Runtime<App>| {
        rt.update(|_, tx| tx.focus(field.clone(), false));
        settle(rt, 2);
        rt.key(text(words));
        settle(rt, 2);
    };
    match window {
        None => act(rt),
        Some(key) => rt.with_window(key, act).expect("the second window is open"),
    }
}

/// Puts the caret of `agent`'s message box in the main window after its
/// words, where a person typing on would put it: the main window's caret
/// stays where it was when the other window wrote.
fn caret_to_end(rt: &mut Runtime<App>, agent: &str) {
    rt.update(|s, tx| {
        let field = s.chat_draft_field(tx.window_key(), agent, None);
        let end = field.text.len();
        field.set_selection(end, end);
    });
}

/// The last field of `agent`'s message box as the window `window` edits it.
fn field<'a>(rt: &'a Runtime<App>, window: Option<&str>, agent: &str) -> &'a TextEdit {
    &rt.state
        .chat_editor(window, agent)
        .expect("the window's editors over the message")
        .editor
        .draft
        .after
}

/// Whether the message box drawn in `drawn` shows `words`.
fn box_shows(drawn: &[ElementInfo], agent: &str, words: &str) -> bool {
    let field = words_key(PANE, agent);
    drawn.iter().any(|element| {
        !element.exiting && element.path.contains(&field) && element.text.as_deref() == Some(words)
    })
}

#[test]
fn chat_removal_undo_restores_the_shared_file_from_the_other_window() {
    let (mut rt, b, agent) = one_chat_in_both();
    type_in(&mut rt, Some(&b), &agent, "Shared words");
    let owner = agent.clone();
    rt.update(move |s, _| super::chat_files::stage(s, &owner, "one.txt"));
    settle(&mut rt, 2);
    let button = super::rect_of(&rt, "unstage-0").unwrap();
    super::click(&mut rt, button);
    assert!(rt.state.composer(&agent).unwrap().files.staged.is_empty());
    rt.with_window(&b, |window| super::chat_files::undo_key(window, false))
        .expect("the second window is open");
    assert_eq!(
        rt.state.composer(&agent).unwrap().files.staged[0].name,
        "one.txt"
    );
    assert_eq!(field(&rt, Some(&b), &agent).text, "Shared words");
    assert!(field(&rt, Some(&b), &agent).has_history());
}

#[test]
fn typing_in_one_window_shows_in_the_other_and_each_keeps_its_own_caret_and_undo() {
    let (mut rt, b, agent) = one_chat_in_both();
    let in_b = Some(b.as_str());
    type_in(&mut rt, in_b, &agent, "Hello");
    // B's caret stands inside its words.
    let at = agent.clone();
    in_window(&mut rt, &b, move |s, tx| {
        s.chat_draft_field(tx.window_key(), &at, None)
            .set_selection(2, 2);
    });
    assert!(field(&rt, in_b, &agent).has_history(), "B typed");

    caret_to_end(&mut rt, &agent);
    type_in(&mut rt, A, &agent, " there");
    let drawn = draw_b(&mut rt, &b);
    let words = "Hello there";
    assert_eq!(rt.state.composer(&agent).unwrap().draft.text, words);
    assert!(box_shows(&drawn, &agent, words), "B draws A's words");
    let b_field = field(&rt, in_b, &agent);
    assert_eq!(b_field.text, words, "B's editor holds A's words");
    assert_eq!(
        rt.state.chat_editor(in_b, &agent).unwrap().editor.seen(),
        rt.state.composer(&agent).unwrap().draft.revision(),
        "B has seen the shared draft's revision it draws"
    );
    assert_eq!(
        (b_field.anchor, b_field.focus),
        (2, 2),
        "B's caret stayed where B left it"
    );
    assert!(
        !b_field.has_history(),
        "B's undo would take back words that are no longer as B typed them"
    );
    let a_field = field(&rt, A, &agent);
    assert_eq!(a_field.text, words);
    assert_eq!(
        (a_field.anchor, a_field.focus),
        (words.len(), words.len()),
        "A's caret is A's own"
    );
    assert!(a_field.has_history(), "A keeps the undo of what A typed");
}

#[test]
fn an_edit_in_one_window_ends_the_others_composition_without_writing_it() {
    let (mut rt, b, agent) = one_chat_in_both();
    let in_b = Some(b.as_str());
    type_in(&mut rt, in_b, &agent, "Draft ");
    rt.with_window(&b, |window| {
        window.ime(Ime::Preedit("\u{304b}".into(), None, Vec::new()));
        settle(window, 2);
    })
    .expect("the second window is open");
    assert!(
        field(&rt, in_b, &agent).is_composing(),
        "B's input method is composing"
    );

    caret_to_end(&mut rt, &agent);
    type_in(&mut rt, A, &agent, "more");
    draw_b(&mut rt, &b);
    let words = "Draft more";
    let b_field = field(&rt, in_b, &agent);
    assert!(
        !b_field.is_composing(),
        "B's composition ended when A changed the words under it"
    );
    assert_eq!(b_field.text, words, "the composition was not written");
    assert!(!b_field.has_history(), "A's edit cleared B's undo");
    assert_eq!(rt.state.composer(&agent).unwrap().draft.text, words);
}

fn record_checks_in(rt: &mut Runtime<App>, b: &str) {
    in_window(rt, b, |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate =
            alfonso_core::gate::Gate::settled(crate::gate::now(s));
        s.screen_reader.recorded = Some(crate::source::screen_reader::Recorder::new(8));
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.data.sign_ins_transport_epoch = Some(8);
    });
}

/// A message written in one window goes from the other only once that
/// window has drawn it: a press there before then sends nothing and draws
/// the words. The send then takes the message out of both windows' boxes.
#[test]
fn a_message_a_window_has_not_drawn_yet_is_not_sent_from_it() {
    let (mut rt, b, agent) = one_chat_in_both();
    let in_b = Some(b.as_str());
    type_in(&mut rt, in_b, &agent, "Hello");
    record_checks_in(&mut rt, &b);
    caret_to_end(&mut rt, &agent);
    type_in(&mut rt, A, &agent, " there");
    let words = "Hello there";
    assert_eq!(rt.state.composer(&agent).unwrap().draft.text, words);
    // Both editors follow each edit, but the last frame in B still shows
    // the old words. Exercise the handler before B draws another frame.
    assert_eq!(field(&rt, in_b, &agent).text, words);
    let before = rt.with_window(&b, |window| window.elements()).unwrap();
    assert!(box_shows(&before, &agent, "Hello"));
    in_window(&mut rt, &b, |s, tx| {
        assert!(!s.chat_send(&agent, false, "send", "chat-2", false, tx));
    });
    let checks = |rt: &Runtime<App>| rt.state.screen_reader.recorded.as_ref().unwrap().asks.len();
    assert_eq!(checks(&rt), 0, "B asked to confirm words it had not drawn");
    assert!(
        rt.state.chat_send_operations.is_empty(),
        "B sent words it had not drawn"
    );
    assert_eq!(rt.state.composer(&agent).unwrap().draft.text, words);

    let drawn = draw_b(&mut rt, &b);
    assert!(box_shows(&drawn, &agent, words), "B draws A's words");
    rt.with_window(&b, super::physical_return)
        .expect("B is still open");
    assert_eq!(checks(&rt), 0, "a physical key did not need a check");
    assert_eq!(
        rt.state.chat_send_operations.len(),
        1,
        "B sends the words it drew"
    );
    assert_eq!(rt.state.composer(&agent).unwrap().draft.text, "");
    settle(&mut rt, 2);
    assert_eq!(field(&rt, A, &agent).text, "", "the message left A's box");
}

#[test]
fn a_press_started_before_another_window_edited_does_not_send_the_new_draft() {
    for edit in [false, true] {
        let (mut rt, b, agent) = one_chat_in_both();
        record_checks_in(&mut rt, &b);
        type_in(&mut rt, Some(&b), &agent, "Hello");
        let (x, y) = rt
            .with_window(&b, |window| {
                let [x, y, w, h] = super::rect_of(window, "send").unwrap();
                let point = (x + w / 2., y + h / 2.);
                window.pointer_down(point.0, point.1);
                window.frame(0.);
                point
            })
            .unwrap();
        assert!(rt.state.chat_send_operations.is_empty());
        if edit {
            caret_to_end(&mut rt, &agent);
            type_in(&mut rt, A, &agent, " there");
        }
        let drawn = draw_b(&mut rt, &b);
        assert!(box_shows(
            &drawn,
            &agent,
            if edit { "Hello there" } else { "Hello" }
        ));
        rt.with_window(&b, |window| {
            window.pointer_up(x, y);
            settle(window, 2);
        })
        .unwrap();
        assert!(
            rt.state
                .screen_reader
                .recorded
                .as_ref()
                .unwrap()
                .asks
                .is_empty()
        );
        if edit {
            assert!(
                rt.state.chat_send_operations.is_empty(),
                "the old press sent new words"
            );
            assert_eq!(rt.state.composer(&agent).unwrap().draft.text, "Hello there");
            rt.with_window(&b, |window| {
                let area = super::rect_of(window, "send").unwrap();
                super::click(window, area);
            })
            .unwrap();
        }
        assert_eq!(rt.state.chat_send_operations.len(), 1);
        assert_eq!(
            rt.state.chat_send_operations[0].choice,
            if edit { "Hello there" } else { "Hello" }
        );
    }
}

#[test]
fn a_checked_return_in_b_cannot_send_an_edit_from_a() {
    use subc_client_rs::AppConfirmScreenReaderOutcome::Confirmed;

    for edit in [false, true] {
        let (mut rt, b, agent) = one_chat_in_both();
        record_checks_in(&mut rt, &b);
        type_in(&mut rt, Some(&b), &agent, "Hello");
        rt.with_window(&b, |window| super::press_return(window, false))
            .unwrap();
        assert!(rt.state.chat_send_operations.is_empty());
        assert_eq!(rt.state.composer(&agent).unwrap().draft.text, "Hello");
        assert_eq!(
            rt.state.screen_reader.recorded.as_ref().unwrap().asks.len(),
            1
        );
        if edit {
            caret_to_end(&mut rt, &agent);
            type_in(&mut rt, A, &agent, " there");
        }
        let at = crate::gate::now(&rt.state);
        let check = &mut rt.state.screen_reader.recorded.as_mut().unwrap().asks[0];
        let waiting = check.answer(Confirmed { window_ms: 0 }, at);
        settle(&mut rt, 2);
        assert!(
            rt.state.chat_send_operations.is_empty(),
            "A used B's confirmation"
        );
        draw_b(&mut rt, &b);
        let draft = &rt.state.composer(&agent).unwrap().draft.text;
        if edit {
            assert!(rt.state.chat_send_operations.is_empty());
            assert_eq!(draft, "Hello there");
        } else {
            assert!(waiting);
            assert_eq!(rt.state.chat_send_operations.len(), 1);
            assert_eq!(rt.state.chat_send_operations[0].choice, "Hello");
            assert!(draft.is_empty());
        }
    }
}
