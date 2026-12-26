//! An ask in two windows. One window at most shows a given ask: opening it
//! in another brings the window showing it forward, or, where the system
//! won't, moves it there as it stands. Its fields' words go with it, each
//! window edits them through editors of its own, and a send from a window
//! that has not yet drawn words written elsewhere sends nothing. Each
//! window's dialog keeps the width it was drawn at; a document reader keeps
//! the width it was drawn at, and which attachment versions it opened, per
//! window too.

use alfonso_core::gate::{Gate, Press, Refusal};
use alfonso_core::model::{AskKind, Source};
use alfonso_core::one_holder::Activation;
use alfonso_core::panes::ask_dialog::answer::ARMED_FOR;
use rune::{Runtime, TextEdit};

use super::answer_tests::list_asks;
use super::{ASKED, Armed, Dialog};
use crate::dialog::one_holder::{By, answer_raises, take_raised};
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, rect_of, settle};
use crate::state::App;

/// The main window, as a handler running in a headless main window names
/// it.
const A: Option<&str> = None;

/// The ids of the sample's waiting asks that are not approvals.
fn asks(rt: &Runtime<App>) -> Vec<String> {
    rt.state
        .model
        .asks
        .iter()
        .filter(|ask| ask.kind != AskKind::Approval)
        .map(|ask| ask.id.clone())
        .collect()
}

/// Opens ask `id` by a press in the window `window`.
fn open(rt: &mut Runtime<App>, window: Option<&str>, id: &str) {
    let id = id.to_owned();
    let act = move |s: &mut App, tx: &mut rune::Tx| {
        assert!(super::open(s, By::Press(tx), &id));
    };
    match window {
        None => rt.update(act),
        Some(key) => in_window(rt, key, act),
    }
}

/// The ask the window `window` shows, by id, and the option a first press
/// readied in it.
fn shown(rt: &Runtime<App>, window: Option<&str>) -> Option<(String, Option<Armed>)> {
    match &*rt.state.windows.get(window).dialog {
        Some(Dialog::Ask(opened)) => Some((opened.id.clone(), opened.armed.map(|(what, _)| what))),
        _ => None,
    }
}

/// Two windows, the second narrower, each showing a waiting ask of its
/// own, each drawn. Returns the runtime and the second window's key.
fn two_asks() -> (Runtime<App>, String) {
    let (mut rt, b) = two_windows();
    rt.with_window(&b, |window| window.set_viewport((640., 800.), 1.))
        .expect("the second window is open");
    let asks = asks(&rt);
    assert!(asks.len() >= 2, "the sample has two waiting asks");
    open(&mut rt, A, &asks[0]);
    open(&mut rt, Some(&b), &asks[1]);
    settle(&mut rt, 3);
    draw_b(&mut rt, &b);
    (rt, b)
}

/// Lets the second window draw until it settles, and returns what it drew.
fn draw_b(rt: &mut Runtime<App>, b: &str) -> Vec<rune::ElementInfo> {
    rt.with_window(b, |window| {
        settle(window, 3);
        window.elements()
    })
    .expect("the second window is open")
}

/// Writes `words` at the caret of the question field in the window
/// `window`, as typing does, and passes them on as the field's change
/// handler does.
fn write(rt: &mut Runtime<App>, window: Option<&str>, ask: &str, words: &'static str) {
    let ask = ask.to_owned();
    let act = move |s: &mut App, tx: &mut rune::Tx| {
        super::field_editor(s, tx.window_key(), &ask, ASKED)
            .after
            .insert(words);
        super::keep_field(s, tx.window_key(), &ask, ASKED);
    };
    match window {
        None => rt.update(act),
        Some(key) => in_window(rt, key, act),
    }
}

/// The question field as the window `window` edits it.
fn question<'a>(rt: &'a Runtime<App>, window: Option<&str>, ask: &str) -> &'a TextEdit {
    let key = super::draft_at(ask, ASKED);
    &rt.state
        .windows
        .find(window)
        .and_then(|held| held.boxes.ask(&key))
        .expect("the window's editors over the question")
        .draft
        .after
}

/// The ask as it stood in A, typed in and readied, moves to B when B opens
/// it and the system won't bring A forward. B's editors are B's own: its
/// person's edit reaches A's editors, which keep A's caret and lose an undo
/// that no longer matches the words.
#[test]
fn an_ask_moves_to_the_other_window_with_its_words_and_each_keeps_its_own_caret_and_undo() {
    let (mut rt, b) = two_windows();
    let id = asks(&rt)[0].clone();
    let in_b = Some(b.as_str());
    open(&mut rt, A, &id);
    settle(&mut rt, 3);
    write(&mut rt, A, &id, "Where");
    let ask = id.clone();
    rt.update(move |s, tx| {
        super::field_editor(s, tx.window_key(), &ask, ASKED)
            .after
            .set_selection(2, 2);
        super::picture_readied(s, tx.window_key(), 0);
    });
    assert!(question(&rt, A, &id).has_history(), "A typed");

    answer_raises(Activation::Unsupported);
    take_raised();
    open(&mut rt, in_b, &id);
    assert_eq!(take_raised(), ["main"], "B asked for A to come forward");
    assert_eq!(shown(&rt, A), None, "the ask left A");
    assert_eq!(
        shown(&rt, in_b),
        Some((id.clone(), Some(Armed::Option(0)))),
        "the ask came to B as it stood, its option still readied"
    );
    let drawn = draw_b(&mut rt, &b);
    assert!(
        drawn
            .iter()
            .any(|element| !element.exiting && element.text.as_deref() == Some("Where")),
        "B draws A's words"
    );
    assert!(
        !question(&rt, in_b, &id).has_history(),
        "B has no undo of A's typing"
    );

    let ask = id.clone();
    in_window(&mut rt, &b, move |s, tx| {
        let field = &mut super::field_editor(s, tx.window_key(), &ask, ASKED).after;
        let end = field.text.len();
        field.set_selection(end, end);
    });
    write(&mut rt, in_b, &id, " now?");
    settle(&mut rt, 2);
    let words = "Where now?";
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), words);
    let a_field = question(&rt, A, &id);
    assert_eq!(a_field.text, words);
    assert_eq!((a_field.anchor, a_field.focus), (2, 2), "A's caret is A's");
    assert!(!a_field.has_history(), "B's edit cleared A's undo");
    let b_field = question(&rt, in_b, &id);
    assert_eq!((b_field.anchor, b_field.focus), (words.len(), words.len()));
    assert!(b_field.has_history(), "B keeps the undo of what B typed");
}

/// A readied option goes along when its ask moves to a window opened later,
/// whose own clock is far behind the first one's. It is let go there after
/// the same few seconds, so that a press long after can't answer.
#[test]
fn a_readied_option_is_let_go_in_time_in_the_younger_window_its_ask_moved_to() {
    let (mut rt, b) = two_windows();
    let in_b = Some(b.as_str());
    let id = {
        let mut asks = rt.state.model.asks.iter();
        let ask = asks
            .find(|ask| ask.kind == AskKind::Ask && ask.hire.is_none() && !ask.options.is_empty());
        ask.expect("the sample has an ask with options").id.clone()
    };
    rt.update(|s, _| {
        list_asks(s);
        s.model.source = Source::Live;
    });
    rt.frame(30.);
    open(&mut rt, A, &id);
    settle(&mut rt, 3);
    let option = rect_of(&rt, "option-1").expect("the first option");
    click(&mut rt, option);
    let readied =
        |rt: &Runtime<App>, window: Option<&str>| shown(rt, window).and_then(|(_, armed)| armed);
    assert!(readied(&rt, A).is_some(), "one press readies it");

    answer_raises(Activation::Unsupported);
    take_raised();
    open(&mut rt, in_b, &id);
    take_raised();
    draw_b(&mut rt, &b);
    assert!(readied(&rt, in_b).is_some(), "it came readied");
    rt.with_window(&b, |window| {
        window.frame(ARMED_FOR.as_secs_f64() + 0.2);
        settle(window, 1);
    })
    .expect("the second window is open");
    assert_eq!(shown(&rt, in_b), Some((id, None)), "it stayed readied");
}

/// An ask one window shows is brought forward when the other opens it, and
/// not opened a second time. The window brought forward waits out its
/// input gate again, so a press on its way can't act there.
#[test]
fn an_ask_open_in_one_window_is_brought_forward_when_the_other_opens_it() {
    let (mut rt, b) = two_windows();
    let id = asks(&rt)[0].clone();
    open(&mut rt, A, &id);
    settle(&mut rt, 3);
    rt.update(|s, _| *s.windows.get_mut(A).gate = Gate::settled(crate::gate::now(s)));

    answer_raises(Activation::Activated);
    take_raised();
    open(&mut rt, Some(&b), &id);
    assert_eq!(take_raised(), ["main"], "B asked for A to come forward");
    assert_eq!(
        shown(&rt, A),
        Some((id.clone(), None)),
        "A still shows the ask"
    );
    assert_eq!(shown(&rt, Some(&b)), None, "B opened no second copy");
    assert_eq!(
        rt.state
            .windows
            .get(A)
            .gate
            .check_press(Press::Direct, crate::gate::now(&rt.state)),
        Err(Refusal::TooSoon),
        "A waits out its dwell again after coming forward"
    );

    // Opening it with nothing the person did leaves it where it is.
    let ask = id.clone();
    in_window(&mut rt, &b, move |s, tx| {
        let here = s.windows.id_of(tx.window_key());
        assert!(super::open(s, By::Itself(here), &ask));
    });
    assert_eq!(take_raised(), Vec::<String>::new(), "nothing came forward");
    assert_eq!(shown(&rt, Some(&b)), None);
    assert_eq!(shown(&rt, A), Some((id.clone(), None)));

    // Another ask opens in B beside the one A shows.
    let other = asks(&rt)[1].clone();
    open(&mut rt, Some(&b), &other);
    assert_eq!(take_raised(), Vec::<String>::new());
    assert_eq!(shown(&rt, Some(&b)), Some((other, None)));
    assert_eq!(shown(&rt, A), Some((id, None)));
}

/// A question written in one window goes from the other only once that
/// window has drawn it: its press before then sends nothing and draws the
/// words. The send then empties the field.
#[test]
fn a_question_a_window_has_not_drawn_yet_is_not_sent_from_it() {
    let (mut rt, b) = two_windows();
    let id = asks(&rt)[0].clone();
    open(&mut rt, A, &id);
    settle(&mut rt, 3);
    write(&mut rt, A, &id, "Which branch?");
    answer_raises(Activation::Unsupported);
    open(&mut rt, Some(&b), &id);
    let send = |s: &mut App, tx: &mut rune::Tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.last_answer_operation = None;
        super::send::question(s, "ask-question-send", tx);
    };
    // B's first frame has not run: B never drew the words it would send.
    in_window(&mut rt, &b, send);
    assert_eq!(
        rt.state.panes.ask_dialog.last_answer_operation, None,
        "B sent words it had not drawn"
    );
    assert_eq!(
        rt.state.panes.ask_dialog.written(&id, ASKED),
        "Which branch?"
    );

    draw_b(&mut rt, &b);
    // The person's own click in B, which drew the words: a press with no
    // pointer or physical key behind it would ask the computer check first.
    in_window(&mut rt, &b, |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.last_answer_operation = None;
    });
    rt.with_window(&b, |window| {
        let send = format!("{}-send", super::parts::QUESTION);
        let button = crate::screen_tests::rect_of(window, &send)
            .expect("B draws the question's send button");
        crate::screen_tests::click(window, button);
        settle(window, 2);
    })
    .expect("the second window is open");
    assert!(
        rt.state.panes.ask_dialog.last_answer_operation.is_some(),
        "B sends the words it drew"
    );
    assert_eq!(rt.state.panes.ask_dialog.written(&id, ASKED), "");
}

#[test]
fn each_windows_ask_dialog_keeps_the_width_it_was_drawn_at() {
    let (mut rt, b) = two_asks();
    let wide = super::drawn_width(&rt.state, A);
    let narrow = super::drawn_width(&rt.state, Some(b.as_str()));
    assert!(
        narrow > 0. && narrow < wide,
        "B drew its dialog to fit its narrower window: {narrow} beside {wide}"
    );
    // Frames that alternate between the windows leave each its own width.
    settle(&mut rt, 2);
    draw_b(&mut rt, &b);
    assert_eq!(super::drawn_width(&rt.state, A), wide, "A's width is A's");
    settle(&mut rt, 2);
    assert_eq!(
        super::drawn_width(&rt.state, Some(b.as_str())),
        narrow,
        "B's width is B's"
    );
}

/// The width the window `window` last drew its document reader at.
fn reader_width(rt: &Runtime<App>, window: Option<&str>) -> f32 {
    crate::panes::document::drawn_width(&rt.state, window)
}

#[test]
fn each_window_keeps_the_width_and_the_attachment_versions_of_its_own_reader() {
    let (mut rt, b) = two_windows();
    rt.with_window(&b, |window| window.set_viewport((640., 800.), 1.))
        .expect("the second window is open");
    let ask = super::scenes::long_ask(&mut rt.state, 1);
    let document =
        alfonso_core::panes::document::attachment_at(&ask, 0).expect("the ask's first file");
    let alfonso_core::history::Document::Attachment {
        ask,
        index,
        artifact,
        ..
    } = document.clone()
    else {
        panic!("an attachment")
    };
    let opened = document.clone();
    rt.update(move |s, tx| crate::panes::document::open(s, opened, Some(tx)));
    settle(&mut rt, 3);
    let wide = reader_width(&rt, A);
    assert!(wide > 0., "A drew its reader");
    assert_eq!(
        crate::panes::document::last(&rt.state, A, &ask, index),
        Some(artifact.as_str()),
        "A remembers the version it opened"
    );
    assert_eq!(
        crate::panes::document::last(&rt.state, Some(b.as_str()), &ask, index),
        None,
        "B opened no version of the attachment"
    );

    in_window(&mut rt, &b, move |s, tx| {
        crate::panes::document::open(s, document, Some(tx));
    });
    draw_b(&mut rt, &b);
    let narrow = reader_width(&rt, Some(b.as_str()));
    assert!(
        narrow > 0. && narrow < wide,
        "B drew its reader to fit its narrower window: {narrow} beside {wide}"
    );
    assert_eq!(
        reader_width(&rt, A),
        wide,
        "B's draw left the width A drew its reader at"
    );
}
