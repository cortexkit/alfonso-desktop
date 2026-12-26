//! Window tests of a question about an ask that Agent Coordination doesn't
//! take: its bubble stays where it is with one line under it, it goes again
//! by itself only while nothing can have been taken, and Edit alone puts it
//! back into the box.

use std::sync::Arc;

use alfonso_core::attachments::Staged;
use alfonso_core::gate::Gate;
use alfonso_core::model::{Source, ThreadEntry};
use alfonso_core::one_holder::Activation;
use alfonso_core::panes::ask_dialog::unsent as rules;
use alfonso_core::wire::Op;
use alfonso_core::wire::asks::Refused;
use rune::{Key, KeyEvent, Mods, PhysicalInput, PhysicalKeyCode, Runtime};

use super::answer_tests::{
    Shared, land_question, list_asks, live, opened, ops, physical, press, sent, write,
};
use super::unsent::{EDIT, LINE, SEND};
use super::*;
use crate::AskScene;
use crate::dialog::one_holder::{answer_raises, take_raised};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, physical_return, rect_of, settle, top_of};

const WORDS: &str = "Which gate should the volunteers use?";
const NEXT: &str = "And at what time?";

type Reply = Result<Option<Vec<ThreadEntry>>, Refused>;

fn no_link() -> Reply {
    Err(rules::no_connection())
}

fn refused() -> Reply {
    Err(Refused {
        answered: true,
        ..Refused::new("This ask does not take photos.")
    })
}

fn lost() -> Reply {
    Err(Refused {
        maybe_sent: true,
        ..Refused::new("Agent Coordination didn\u{2019}t answer in time.")
    })
}

/// A live window whose ask holds [`WORDS`] in its question box, sent with
/// Return, and whose tries come back as `replies` says; later ones are held
/// back.
fn asked(replies: Vec<Reply>) -> (Runtime<App>, Shared, String) {
    let (mut rt, wire) = live(AskScene::Plain, replies);
    let id = opened(&rt).unwrap();
    write(&mut rt, ASKED, WORDS);
    press(&mut rt, Key::Text("q".into()));
    physical_return(&mut rt);
    settle(&mut rt, 3);
    (rt, wire, id)
}

/// `seconds` on the window's clock, a quarter second a frame.
fn pass(rt: &mut Runtime<App>, seconds: f64) {
    for _ in 0..(seconds * 4.).round() as usize {
        rt.frame(0.25);
    }
}

fn press_on(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    click(rt, rect);
    settle(rt, 3);
}

/// Where the question's bubble lands: after the entries the ask holds.
fn thread_length(rt: &Runtime<App>, id: &str) -> usize {
    let ask = rt.state.model.asks.iter().find(|ask| ask.id == id);
    ask.expect("the ask is listed").thread.len()
}

/// The question as Agent Coordination records it, by the request it got.
fn entry(wire: &Shared) -> ThreadEntry {
    let request = &sent(wire)[0];
    ThreadEntry {
        who: "user".into(),
        text: request["requestText"].as_str().unwrap().into(),
        at_ms: request["atMs"].as_i64().unwrap(),
        attachments: Vec::new(),
        delivered_ms: None,
    }
}

/// The watch brings `entry` to the thread of ask `id`.
fn watch_brings(rt: &mut Runtime<App>, id: &str, entry: ThreadEntry) {
    let id = id.to_owned();
    rt.update(move |s, _| {
        let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
        ask.thread.push(entry);
    });
}

/// How often this frame draws [`WORDS`] in the thread, and in the box.
fn places(rt: &Runtime<App>) -> (usize, usize) {
    let (mut thread, mut field) = (0, 0);
    for element in rt.elements() {
        if element.exiting || element.text.as_deref() != Some(WORDS) {
            continue;
        }
        if element.path.contains("ask-bubble-") {
            thread += 1;
        } else if element.path.contains(QUESTION) {
            field += 1;
        }
    }
    (thread, field)
}

/// From the frame before Return to the thread's own entry, every frame draws
/// the words once: in the box before Return, and from then on in the same
/// bubble, which neither moves nor changes size when the line appears under
/// it, when the question goes again or when the thread's entry takes over.
#[test]
fn the_words_stand_in_one_place_in_every_frame_and_the_bubble_never_moves() {
    let (mut rt, wire) = live(AskScene::Plain, vec![no_link(), no_link()]);
    let id = opened(&rt).unwrap();
    let at = thread_length(&rt, &id);
    write(&mut rt, ASKED, WORDS);
    press(&mut rt, Key::Text("q".into()));
    settle(&mut rt, 20);
    assert_eq!(places(&rt), (0, 1), "the words aren't in the box");

    let mut bubble = None;
    let mut frames = |rt: &mut Runtime<App>, step: &str, count: usize, dt: f64| {
        for frame in 0..count {
            rt.frame(dt);
            let case = format!("{step}, frame {frame}");
            assert_eq!(places(rt), (1, 0), "{case}");
            let now = rect_of(rt, &parts::bubble_key(at)).expect("the bubble");
            assert_eq!(*bubble.get_or_insert(now), now, "{case}: the bubble moved");
        }
    };
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: PhysicalKeyCode::Enter,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent::from(Key::Enter),
            None,
        );
        frames(&mut rt, "Return", 4, 1. / 60.);
    }
    assert_eq!(sent(&wire).len(), 1);
    let line = rect_of(&rt, LINE).expect("no line under the question");
    let stands = rect_of(&rt, &parts::bubble_key(at)).unwrap();
    assert!(line[1] >= stands[1] + stands[3], "the line isn't under it");
    frames(&mut rt, "waiting", 24, 0.25);
    assert_eq!(
        sent(&wire).len(),
        2,
        "it didn't go again after five seconds"
    );
    assert_eq!(rect_of(&rt, LINE), Some(line), "a try moved the line");
    frames(&mut rt, "waiting again", 24, 0.25);
    assert_eq!(sent(&wire).len(), 3);

    // The watch brings the entry before this try's answer.
    watch_brings(&mut rt, &id, entry(&wire));
    frames(&mut rt, "the thread's entry", 4, 1. / 60.);
    assert!(rect_of(&rt, LINE).is_none(), "the line outlived the entry");
    land_question(&mut rt, &wire, lost());
    frames(&mut rt, "the late answer", 30, 0.25);
    assert_eq!(thread_length(&rt, &id), at + 1);
    assert!(rect_of(&rt, &parts::bubble_key(at + 1)).is_none());
    let bytes = sent(&wire);
    assert_eq!(bytes.len(), 3, "a recorded question went again");
    assert!(
        bytes.iter().all(|request| *request == bytes[0]),
        "a later try sent something else: {bytes:?}"
    );
    assert!(rt.state.drafts.get(&ask_key(&id, ASKED)).is_none());
}

/// Refused and lost questions keep their places too, and the thread's entry
/// can come for either by itself.
#[test]
fn a_refused_or_lost_question_keeps_its_place_until_the_thread_holds_it() {
    for (reply, words, offers) in [
        (
            refused(),
            "Not sent: This ask does not take photos.",
            "Try again",
        ),
        (lost(), rules::MAY_HAVE_BEEN_SENT, "Send again"),
    ] {
        let (mut rt, wire, id) = asked(vec![reply]);
        assert_eq!(places(&rt), (1, 0), "{offers}");
        let at = thread_length(&rt, &id);
        let bubble = rect_of(&rt, &parts::bubble_key(at));
        assert!(top_of(&rt, words).is_some(), "{offers}: no line");
        assert!(top_of(&rt, offers).is_some(), "{offers}");
        assert!(
            rect_of(&rt, "ask-status").is_none(),
            "{offers}: the foot says something about a question"
        );
        pass(&mut rt, 60.);
        assert_eq!(sent(&wire).len(), 1, "{offers}: it went by itself");
        watch_brings(&mut rt, &id, entry(&wire));
        settle(&mut rt, 3);
        assert!(rect_of(&rt, LINE).is_none(), "{offers}");
        assert_eq!(rect_of(&rt, &parts::bubble_key(at)), bubble, "{offers}");
        assert!(rect_of(&rt, &parts::bubble_key(at + 1)).is_none());
        assert!(rt.state.drafts.get(&ask_key(&id, ASKED)).is_none());
    }
}

/// What lets a question that waits go at once does nothing for one that may
/// have arrived.
fn come_back(rt: &mut Runtime<App>, connection: u64) {
    rt.update(move |s, tx| {
        s.data.sign_ins_transport_epoch = Some(connection);
        crate::windows::focus(s, true, tx);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(rt, 3);
}

#[test]
fn a_question_whose_answer_was_lost_goes_again_only_on_a_press() {
    let (mut rt, wire, _) = asked(vec![no_link(), lost()]);
    pass(&mut rt, 6.);
    assert_eq!(sent(&wire).len(), 2, "the wait didn't end in a try");
    assert!(top_of(&rt, rules::MAY_HAVE_BEEN_SENT).is_some());
    // The question's line says it may have been sent, so the one under the
    // box mustn't say that it wasn't.
    assert!(top_of(&rt, rules::UNCLEAR_ABOVE).is_some());
    assert!(top_of(&rt, rules::NOT_SENT_ABOVE).is_none());
    pass(&mut rt, 120.);
    come_back(&mut rt, 3);
    pass(&mut rt, 10.);
    assert_eq!(sent(&wire).len(), 2, "it went again by itself");

    crate::gate::take_authorized();
    press_on(&mut rt, SEND);
    let requests = sent(&wire);
    assert_eq!(requests.len(), 3, "the press sent nothing");
    assert_eq!(requests[2], requests[0], "it isn't the same question");
    assert_eq!(crate::gate::take_authorized().len(), 1);
    // The press shows on its way, and a second one sends nothing more.
    assert!(super::tick_tests::on_its_way(&rt));
    press_on(&mut rt, SEND);
    assert_eq!(sent(&wire).len(), 3);
    // That this try left by no link says nothing about the lost one.
    land_question(&mut rt, &wire, no_link());
    pass(&mut rt, 60.);
    assert!(top_of(&rt, rules::MAY_HAVE_BEEN_SENT).is_some());
    assert_eq!(sent(&wire).len(), 3);
}

#[test]
fn a_waiting_question_goes_at_once_when_the_link_or_the_person_comes_back() {
    let (mut rt, wire, _) = asked(vec![no_link(); 4]);
    rt.update(|s, tx| crate::windows::focus(s, true, tx));
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 2, "not when a window became active");
    rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(0));
    settle(&mut rt, 3);
    assert_eq!(sent(&wire).len(), 2, "a dropped link let it go");
    rt.update(|s, _| s.data.sign_ins_transport_epoch = Some(4));
    settle(&mut rt, 3);
    assert_eq!(sent(&wire).len(), 3, "not when the link came back");
    // Try now sends it, too.
    press_on(&mut rt, SEND);
    assert_eq!(sent(&wire).len(), 4);
}

/// A window a script drives, or one drawn for a picture, never tries again.
#[test]
fn a_scripted_window_never_sends_a_waiting_question() {
    let (mut rt, wire, _) = asked(vec![no_link(); 4]);
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    pass(&mut rt, 60.);
    press_on(&mut rt, SEND);
    assert_eq!(sent(&wire).len(), 1);
}

/// A try that ends as the one before draws nothing again.
#[test]
fn a_try_that_changes_nothing_builds_no_entry_again() {
    let (mut rt, wire, _) = asked(vec![no_link(); 8]);
    settle(&mut rt, 10);
    let built = super::thread::record_builds(|| pass(&mut rt, 12.));
    assert_eq!(sent(&wire).len(), 3);
    assert_eq!(built, Vec::<usize>::new());
}

/// Two photos of the question's, and one added to the box since.
fn staged(rt: &Runtime<App>, id: &str) -> Vec<String> {
    let kept = rt.state.panes.ask_dialog.kept.get(&draft_at(id, ASKED));
    let staged = kept.map(|kept| kept.staged.iter().map(|file| file.name.clone()));
    staged.into_iter().flatten().collect()
}

#[test]
fn edit_puts_words_quotes_and_photos_in_front_of_what_the_box_holds() {
    let (mut rt, wire) = live(AskScene::Plain, vec![no_link(), no_link()]);
    let id = opened(&rt).unwrap();
    let ask = id.clone();
    rt.update(move |s, tx| {
        for held in s.model.asks.iter_mut().filter(|held| held.id == ask) {
            held.answer_photos = true;
        }
        list_asks(s);
        super::open(s, crate::dialog::one_holder::By::Press(tx), &ask);
        s.close_dialog(crate::state::FIRST);
        super::open(s, crate::dialog::one_holder::By::Press(tx), &ask);
        let draft = super::field_editor(s, crate::state::FIRST, &ask, ASKED);
        assert!(draft.add("The north gate closes."));
        draft.after.insert(WORDS);
        super::keep_field(s, crate::state::FIRST, &ask, ASKED);
        super::scenes::stage_question_photos(s, &ask);
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Text("q".into()));
    physical_return(&mut rt);
    settle(&mut rt, 3);
    let at = thread_length(&rt, &id);
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(staged(&rt, &id), Vec::<String>::new());
    let photo = "ask-thread-photo-pending-0";
    assert!(rect_of(&rt, photo).is_some(), "the photos left the thread");
    pass(&mut rt, 6.);
    assert_eq!(sent(&wire).len(), 2);
    assert!(rect_of(&rt, photo).is_some(), "a try took the photos away");

    // The box takes the next question meanwhile, photos included.
    write(&mut rt, ASKED, NEXT);
    let ask = id.clone();
    let file = Staged {
        name: "Later.png".into(),
        mime: "image/png".into(),
        bytes: Arc::from(alfonso_core::attachments::sample_png(24, 24)),
    };
    rt.update(move |s, _| {
        let kept = s.panes.ask_dialog.kept.entry(draft_at(&ask, ASKED));
        kept.or_default().staged.push(file);
    });
    settle(&mut rt, 2);
    assert_eq!(staged(&rt, &id), ["Later.png"]);

    press_on(&mut rt, EDIT);
    let draft = rt.state.panes.ask_dialog.composer(&id, ASKED).unwrap();
    assert_eq!(draft.quotes[0].quote, "The north gate closes.");
    assert_eq!(draft.text, format!("{WORDS}\n\n{NEXT}"));
    assert_eq!(
        staged(&rt, &id),
        ["Trail marking.png", "Gate sign.png", "Later.png"]
    );
    assert!(rect_of(&rt, &parts::bubble_key(at)).is_none(), "the bubble");
    assert!(rect_of(&rt, LINE).is_none() && rect_of(&rt, photo).is_none());
    pass(&mut rt, 60.);
    assert_eq!(sent(&wire).len(), 2, "a question taken back went again");
}

#[test]
fn the_box_stays_free_and_its_send_is_off_while_a_question_waits() {
    let (mut rt, wire, id) = asked(vec![no_link()]);
    let note = |rt: &Runtime<App>, words: &str| top_of(rt, words).is_some();
    assert!(note(&rt, rules::NOT_SENT_ABOVE), "the line under the box");
    write(&mut rt, ASKED, NEXT);
    let button = format!("{QUESTION}-send");
    let quiet = rt.state.palette.sheet_3;
    let fill = |rt: &Runtime<App>| {
        let drawn = rt.elements().into_iter();
        drawn
            .filter(|element| element.key.as_deref() == Some(button.as_str()))
            .map(|element| element.fill)
            .next()
    };
    settle(&mut rt, 20);
    assert_eq!(fill(&rt), Some(quiet), "Send looks usable");
    press_on(&mut rt, &button);
    rt.update(|_, tx| tx.focus(SURFACE, true));
    settle(&mut rt, 2);
    press(&mut rt, Key::Text("q".into()));
    physical_return(&mut rt);
    settle(&mut rt, 2);
    assert_eq!(sent(&wire).len(), 1, "the next question went");
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), NEXT);

    // Recorded, it frees Send again.
    pass(&mut rt, 6.);
    land_question(&mut rt, &wire, Ok(None));
    settle(&mut rt, 20);
    assert!(!note(&rt, rules::NOT_SENT_ABOVE));
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), NEXT);
    press_on(&mut rt, &button);
    assert_eq!(sent(&wire).len(), 3);
    assert_eq!(sent(&wire)[2]["requestText"], NEXT);
}

/// Closing the dialog changes nothing for a question that waits, and it
/// shows again as it stands.
#[test]
fn a_closed_dialog_leaves_its_question_waiting_and_shows_it_when_opened_again() {
    let (mut rt, wire, id) = asked(vec![no_link(), no_link()]);
    let at = thread_length(&rt, &id);
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    pass(&mut rt, 6.);
    assert_eq!(sent(&wire).len(), 2, "it stopped going with no dialog open");
    let reopen = |rt: &mut Runtime<App>| {
        let id = id.clone();
        rt.update(move |s, tx| {
            super::open(s, crate::dialog::one_holder::By::Press(tx), &id);
        });
        rt.frame(0.);
    };
    reopen(&mut rt);
    assert_eq!(places(&rt), (1, 0), "the first frame after opening again");
    settle(&mut rt, 3);
    assert!(rect_of(&rt, LINE).is_some() && rect_of(&rt, SEND).is_some());

    // Recorded while no dialog is open, it is the thread's own entry when
    // the ask is opened again.
    rt.update(|s, _| s.close_dialog(crate::state::FIRST));
    pass(&mut rt, 6.);
    assert_eq!(sent(&wire).len(), 3);
    let mut thread = rt.state.model.asks.iter().find(|ask| ask.id == id);
    let mut thread = thread.take().unwrap().thread.clone();
    thread.push(entry(&wire));
    land_question(&mut rt, &wire, Ok(Some(thread)));
    reopen(&mut rt);
    settle(&mut rt, 3);
    assert_eq!(places(&rt), (1, 0));
    assert!(rect_of(&rt, LINE).is_none());
    assert_eq!(thread_length(&rt, &id), at + 1);
}

/// The person answers while a question waits: the answer goes even during a
/// try the app makes by itself, the question isn't tried once the ask is
/// over, and its words stay in the drafts.
#[test]
fn answering_the_ask_works_while_a_question_waits_and_keeps_its_words() {
    for during_a_try in [false, true] {
        let (mut rt, wire, id) = asked(vec![no_link()]);
        if during_a_try {
            pass(&mut rt, 6.);
            assert_eq!(sent(&wire).len(), 2, "no try is on its way");
        }
        let before = sent(&wire).len();
        physical(&mut rt, Key::Escape);
        physical(&mut rt, Key::Text("1".into()));
        physical(&mut rt, Key::Text("1".into()));
        assert_eq!(sent(&wire).len(), before + 1, "the answer didn't go");
        assert_eq!(ops(&wire).last(), Some(&Op::CoreAskAnswer));
        // Nothing of the question goes until the answer is known.
        pass(&mut rt, 10.);
        assert_eq!(sent(&wire).len(), before + 1);
        land_question(&mut rt, &wire, Ok(None));
        settle(&mut rt, 3);
        assert_eq!(opened(&rt), None, "the answer was taken");
        assert_eq!(
            rt.state.drafts.ask_writing(&id).as_deref(),
            Some(WORDS),
            "the question's words are gone (during a try: {during_a_try})"
        );
        pass(&mut rt, 60.);
        assert_eq!(sent(&wire).len(), before + 1, "it went to an ended ask");
    }
}

#[test]
fn an_ask_that_ends_elsewhere_keeps_the_words_and_ends_the_tries() {
    for dialog_open in [true, false] {
        let (mut rt, wire, id) = asked(vec![no_link(); 4]);
        if !dialog_open {
            rt.update(|s, _| s.close_dialog(crate::state::FIRST));
        }
        let ask = id.clone();
        rt.update(move |s, _| {
            s.model.asks.retain(|held| held.id != ask);
            list_asks(s);
        });
        pass(&mut rt, 30.);
        assert_eq!(sent(&wire).len(), 1, "it went to an ended ask");
        assert!(rt.state.panes.ask_dialog.sent_questions.is_empty());
        assert_eq!(rt.state.drafts.ask_writing(&id).as_deref(), Some(WORDS));
        assert!(rect_of(&rt, LINE).is_none());
        // The ended ask shows them once, back in the box they came from.
        assert_eq!(rect_of(&rt, "ask-copy-draft").is_some(), dialog_open);
        assert_eq!(places(&rt), (0, usize::from(dialog_open)));
    }
}

/// The key `key` from the person's own keyboard, down and up.
fn own_key(rt: &mut Runtime<App>, key: Key, code: PhysicalKeyCode) {
    for pressed in [true, false] {
        rt.physical_key_input(
            PhysicalInput::Key {
                key: code,
                mods: Mods::default(),
                text: None,
                consumed_mods: Mods::default(),
                pressed,
                repeat: false,
            },
            KeyEvent::from(key.clone()),
            None,
        );
        rt.frame(0.);
    }
    settle(rt, 3);
}

/// Presses Tab until the element `key` holds the keyboard.
fn tab_to(rt: &mut Runtime<App>, key: &str) {
    for _ in 0..80 {
        if crate::screen_tests::keyboard_at(rt).is_some_and(|at| at == key) {
            return;
        }
        rt.key(KeyEvent::from(Key::Tab));
        settle(rt, 2);
    }
    panic!("Tab never reached {key}");
}

#[test]
fn both_buttons_are_reached_with_tab_and_pressed_with_return_or_space() {
    let (mut rt, wire, id) = asked(vec![no_link(), no_link(), no_link()]);
    press(&mut rt, Key::Escape);
    tab_to(&mut rt, SEND);
    own_key(&mut rt, Key::Enter, PhysicalKeyCode::Enter);
    assert_eq!(sent(&wire).len(), 2, "Return on Try now");
    // The button keeps the keyboard through its try.
    tab_to(&mut rt, SEND);
    own_key(&mut rt, Key::Text(" ".into()), PhysicalKeyCode::Space);
    assert_eq!(sent(&wire).len(), 3, "Space on Try now");
    assert_eq!(sent(&wire)[2], sent(&wire)[0]);
    tab_to(&mut rt, EDIT);
    own_key(&mut rt, Key::Enter, PhysicalKeyCode::Enter);
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), WORDS);
    assert_eq!(places(&rt), (0, 1));
    // The words are ready to be changed.
    press(&mut rt, Key::Text(" Now".into()));
    let written = rt.state.panes.ask_dialog.written(&id, ASKED);
    assert!(
        written.contains("Now"),
        "the box has no keyboard: {written}"
    );
}

/// The line is announced to a screen reader when it appears.
#[test]
fn a_screen_reader_hears_the_line() {
    let (rt, _, _) = asked(vec![refused()]);
    let tree = rt.accessibility_tree();
    let said = tree.nodes.iter().filter(|(_, node)| node.live().is_some());
    let said: Vec<_> = said
        .filter_map(|(_, node)| node.label().or(node.value()))
        .collect();
    assert!(
        said.contains(&"Not sent: This ask does not take photos."),
        "{said:?}"
    );
}

/// A window opened later has a younger clock than the first one, whose poll
/// looks at the waiting questions of all. One sent from the later window
/// waits its five seconds there too.
#[test]
fn a_question_from_a_second_window_waits_before_it_goes_again() {
    let (mut rt, b) = two_windows();
    let wire = Shared::default();
    let id = rt.state.model.asks.iter();
    let mut id = id.filter(|ask| ask.kind == AskKind::Ask && ask.hire.is_none());
    let id = id.next().expect("the sample has an ask").id.clone();
    let calls = wire.clone();
    rt.update(move |s, _| {
        list_asks(s);
        s.model.source = Source::Live;
        s.panes.ask_dialog.wire = Some(Box::new(move |_, send| {
            calls.borrow_mut().record(send);
            Some(no_link())
        }));
    });
    rt.frame(30.);
    in_window(&mut rt, &b, move |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        super::open(s, crate::dialog::one_holder::By::Press(tx), &id);
        super::field_editor(s, tx.window_key(), &id, ASKED)
            .after
            .insert(WORDS);
        super::keep_field(s, tx.window_key(), &id, ASKED);
    });
    rt.with_window(&b, |window| {
        settle(window, 3);
        press(window, Key::Text("q".into()));
        physical_return(window);
        settle(window, 3);
    })
    .expect("the second window is open");
    assert_eq!(sent(&wire).len(), 1);
    settle(&mut rt, 3);
    assert_eq!(sent(&wire).len(), 1, "the first window sent it at once");
    pass(&mut rt, 6.);
    assert_eq!(sent(&wire).len(), 2, "the wait didn't end in a try");
}

/// The same question in another window, moved there or opened there afresh,
/// stands as it did, and is taken back for both.
#[test]
fn another_window_shows_the_same_waiting_question() {
    let (mut rt, b) = two_windows();
    let wire = Shared::default();
    let id = rt.state.model.asks.iter();
    let mut id = id.filter(|ask| ask.kind == AskKind::Ask && ask.hire.is_none());
    let id = id.next().expect("the sample has an ask").id.clone();
    let (ask, calls) = (id.clone(), wire.clone());
    rt.update(move |s, tx| {
        list_asks(s);
        s.model.source = Source::Live;
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.wire = Some(Box::new(move |_, send| {
            calls.borrow_mut().record(send);
            Some(no_link())
        }));
        super::open(s, crate::dialog::one_holder::By::Press(tx), &ask);
        super::field_editor(s, tx.window_key(), &ask, ASKED)
            .after
            .insert(WORDS);
        super::keep_field(s, tx.window_key(), &ask, ASKED);
    });
    settle(&mut rt, 3);
    press(&mut rt, Key::Text("q".into()));
    physical_return(&mut rt);
    settle(&mut rt, 3);
    assert_eq!(sent(&wire).len(), 1);
    assert_eq!(places(&rt), (1, 0));

    // The system can't bring the first window forward, so the ask moves.
    for afresh in [false, true] {
        if afresh {
            in_window(&mut rt, &b, |s, tx| s.close_dialog(tx.window_key()));
        }
        answer_raises(Activation::Unsupported);
        let ask = id.clone();
        in_window(&mut rt, &b, move |s, tx| {
            super::open(s, crate::dialog::one_holder::By::Press(tx), &ask);
        });
        take_raised();
        rt.with_window(&b, |window| {
            settle(window, 3);
            assert_eq!(places(window), (1, 0), "afresh: {afresh}");
            assert!(rect_of(window, LINE).is_some(), "afresh: {afresh}");
        })
        .expect("the second window is open");
        settle(&mut rt, 3);
        assert_eq!(places(&rt), (0, 0), "the first window kept it");
    }
    rt.with_window(&b, |window| {
        let edit = rect_of(window, EDIT).expect("Edit in the second window");
        click(window, edit);
        settle(window, 3);
        assert_eq!(places(window), (0, 1));
    })
    .expect("the second window is open");
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), WORDS);
}
