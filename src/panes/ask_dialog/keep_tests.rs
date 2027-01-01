//! Window tests of keeping a question for later from its dialog, and of
//! the title bar's count of asks leaving a kept question out. None of them
//! reaches a module: a live window here has no connection, and the test's
//! wire stands in for it, seeing each request as it would go and answering
//! with the reply Prefrontal recorded in `ask-keep-for-later-v1`.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::model::{AskKind, KeptForLater, Source};
use alfonso_core::panes::ask_dialog::{self as rules, answer};
use alfonso_core::wire::ask_keep::{self, Keep};
use alfonso_core::wire::asks::Pending;
use alfonso_core::wire::snapshot::Update;
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::Value;

use super::*;
use crate::screen_tests::{physical_return, rect_of, settle, top_of, window_of};
use crate::{AskScene, ask_scene};

mod checks;

/// The params of each keep or stop the wire was given, as they would go.
type Sent = Rc<RefCell<Vec<Value>>>;

const NOTE_WITH: &str = "Waits on the pricing decision.";

fn sample(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

/// The reply Prefrontal recorded in exchange `file`, as the connection
/// hands it over: a success body, or a module's refusal.
fn recorded(file: &str) -> Result<Vec<u8>, subc_client_rs::CallError> {
    let exchange = sample(file);
    if exchange["frame"] == "error" {
        return Err(subc_client_rs::CallError::Module(
            serde_json::from_value(exchange["reply"].clone()).unwrap(),
        ));
    }
    Ok(serde_json::to_vec(&exchange["reply"]).unwrap())
}

/// The request Prefrontal recorded in `file`, for question `id`: the
/// samples name their own question.
fn request(file: &str, id: &str) -> Value {
    let mut params = sample(file)["request"]["params"].clone();
    params["id"] = Value::from(id);
    params
}

/// A window on the design sample with its plain ask open, `kept` for later
/// or not, made a live window with no connection, its gate settled, and a
/// wire that answers each keep or stop with the next of `replies`, the
/// samples' files.
fn live(kept: Option<KeptForLater>, replies: Vec<&'static str>) -> (Runtime<App>, Sent, String) {
    live_in((1400., 900.), AskScene::Plain, kept, replies)
}

/// As [`live`], in a window `size` points wide and high, with the sample
/// ask of `scene` open.
fn live_in(
    size: (f32, f32),
    scene: AskScene,
    kept: Option<KeptForLater>,
    replies: Vec<&'static str>,
) -> (Runtime<App>, Sent, String) {
    let mut rt = window_of(size);
    let sent = Sent::default();
    let wire = sent.clone();
    let mut replies = replies.into_iter();
    rt.update(move |s, _| {
        ask_scene(s, scene);
        if let Some(ask) = s.model.asks.last_mut() {
            ask.kept = kept;
        }
        list(s);
        s.model.source = Source::Live;
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        s.panes.ask_dialog.keep_wire = Some(Box::new(move |id, keep| {
            wire.borrow_mut().push(ask_keep::params(id, keep));
            replies.next().map(recorded)
        }));
    });
    settle(&mut rt, 3);
    let id = match rt.state.windows.first().dialog.as_ref() {
        Some(Dialog::Ask(opened)) => opened.id.clone(),
        _ => panic!("the ask's dialog is open"),
    };
    (rt, sent, id)
}

/// Lists the sample's ask on this computer, as this computer's asks watch
/// would list the question the window shows: a live window keeps or stops
/// keeping only a question its computer still lists as it was shown.
fn list(s: &mut App) {
    let ask = s
        .model
        .asks
        .last()
        .expect("the sample holds an ask")
        .clone();
    let row = Pending {
        asker_agent: Some(ask.agent.clone()),
        ask,
        hire_decision: None,
        asker_session: None,
        head_agent: None,
        settled: false,
        deliver: None,
        revision: 1,
        reply_deliver: Vec::new(),
        revision_deliver: None,
        review_notice: None,
    };
    s.data.asks.apply(Update::All {
        rows: vec![row],
        at: None,
    });
}

fn key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

fn typed(rt: &mut Runtime<App>, words: &str) {
    rt.key(KeyEvent::from(Key::Text(words.into())));
    settle(rt, 3);
}

/// Return in the note from the person's own keyboard, down and up. A
/// Return with no physical key behind it may come from a program, and the
/// computer check confirms such a press first ([`checks`]).
fn enter(rt: &mut Runtime<App>) {
    physical_return(rt);
    settle(rt, 3);
}

fn click(rt: &mut Runtime<App>, control: &str) {
    let rect = rect_of(rt, control).unwrap_or_else(|| panic!("{control} is drawn"));
    crate::screen_tests::click(rt, rect);
    settle(rt, 3);
}

/// The question as the window's asks hold it.
fn kept(rt: &Runtime<App>, id: &str) -> Option<KeptForLater> {
    rt.state
        .model
        .asks
        .iter()
        .find(|ask| ask.id == id)
        .expect("the question is still listed")
        .kept
        .clone()
}

fn in_note_step(rt: &Runtime<App>) -> bool {
    rect_of(rt, keep::NOTE).is_some()
}

/// Where the note step's section is drawn: its caption, field and help.
fn note_section(rt: &Runtime<App>) -> [f32; 4] {
    rect_of(rt, keep::SECTION).expect("the note step's section is drawn")
}

fn bottom([_, y, _, h]: [f32; 4]) -> f32 {
    y + h
}

/// The key of the box for a question to the agent.
fn question_box() -> String {
    composer_key(MentionField::Question)
}

/// Opening the note step in a window `size` points wide, in `two` columns
/// or one, puts its section in the question box's place: the box goes, and
/// the section stands where the box's section stood, from its left edge to
/// its right and down to the line under the box, under the column that
/// scrolls and right above the foot's Park for later. Cancel brings the box
/// back where it was. In two columns the section is not in the left one.
fn note_in_question_box_place(size: (f32, f32), two: bool) {
    let (mut rt, sent, _) = live_in(size, AskScene::Plain, None, vec![]);
    let box_at = rect_of(&rt, &question_box()).expect("the question box is drawn");
    let line_at = rect_of(&rt, QUESTION_LINE).expect("the line under the question box");
    click(&mut rt, keep::KEEP);
    assert!(in_note_step(&rt), "Park for later opened no note");
    assert!(
        rect_of(&rt, &question_box()).is_none(),
        "the question box stayed during the note step"
    );
    let section = note_section(&rt);
    if two {
        let answers = rect_of(&rt, "ask-sections").expect("the left column");
        assert!(
            section[0] >= answers[0] + answers[2],
            "the note's section at {section:?} is in the left column at {answers:?}"
        );
    }
    assert!(
        (section[0] - box_at[0]).abs() < 0.5 && (section[2] - box_at[2]).abs() < 0.5,
        "the note's section spans {section:?}, the question box spanned {box_at:?}"
    );
    assert!(
        (bottom(section) - bottom(line_at)).abs() < 0.5,
        "the note's section ends at {}, the question box's section ended at {}",
        bottom(section),
        bottom(line_at)
    );
    let scrolling = rect_of(&rt, thread_column(two)).expect("the column that scrolls");
    assert!(
        section[1] >= bottom(scrolling) - 0.5,
        "the note's section starts at {} inside the column that scrolls, which ends at {}",
        section[1],
        bottom(scrolling)
    );
    let send = rect_of(&rt, keep::KEEP_SEND).expect("Park for later in the foot");
    assert!(
        bottom(section) <= send[1],
        "the note's section isn't above the foot's Park for later"
    );
    click(&mut rt, keep::KEEP_CANCEL);
    assert!(!in_note_step(&rt), "Cancel left the note step open");
    assert_eq!(
        rect_of(&rt, &question_box()),
        Some(box_at),
        "the question box isn't back where it was after Cancel"
    );
    assert!(sent.borrow().is_empty(), "the note step sent something");
}

/// In two columns the note's section takes the question box's place at the
/// bottom of the right column, by the foot's buttons, and not the top of
/// the left column over the question's ways to answer, the far corner from
/// them.
#[test]
fn the_note_takes_the_question_boxs_place_above_the_foot() {
    note_in_question_box_place((1400., 900.), true);
}

/// In one column the note's section takes the same place: the question
/// box's, under the column that scrolls.
#[test]
fn in_one_column_the_note_takes_the_question_boxs_place_too() {
    note_in_question_box_place((760., 900.), false);
}

/// The note's field has the face of the dialog's other message boxes, as
/// the box for an answer in the person's own words beside it has: the same
/// fill, hairline edge, roundness and height, not a dark edge of its own.
#[test]
fn the_notes_field_looks_like_the_dialogs_message_boxes() {
    let (mut rt, _, _) = live(None, vec![]);
    click(&mut rt, keep::KEEP);
    let drawn = |key: &str| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} is drawn"))
    };
    let note = drawn(keep::NOTE);
    let own = drawn(&composer_key(MentionField::OwnWords));
    assert_ne!(
        note.border_color,
        Some(rt.state.palette.picked_rule),
        "the note's field has a dark edge"
    );
    assert_eq!(
        (note.fill, note.border_color, note.radius),
        (own.fill, own.border_color, own.radius),
        "the note's field differs in fill, edge or roundness from the box for an answer"
    );
    assert!(
        (note.rect[3] - own.rect[3]).abs() < 0.5,
        "the note's field is {} points high, the box for an answer {}",
        note.rect[3],
        own.rect[3]
    );
}

/// With one of the ask's files open, the note's section is pinned under
/// the document, right above the foot's Park for later, in two columns and
/// in one; the document gives up the section's room for it.
#[test]
fn with_a_file_open_the_note_sits_under_it_above_the_foot() {
    // The open file's frame, the document reader's own key.
    const DOCUMENT: &str = "ask-document";
    for (size, two) in [((1400., 900.), true), ((760., 900.), false)] {
        let (mut rt, sent, _) = live_in(size, AskScene::Files, None, vec![]);
        rt.update(|s, tx| set_reading(s, Some(0), Some(tx)));
        settle(&mut rt, 3);
        let open = rect_of(&rt, DOCUMENT).expect("the file is open");
        key(&mut rt, Key::Text("k".into()));
        let stepped = matches!(
            &*rt.state.windows.first().dialog,
            Some(Dialog::Ask(opened)) if opened.keep.note.is_some()
        );
        assert!(stepped, "k opened no note step at {size:?}");
        let field = rect_of(&rt, keep::NOTE)
            .unwrap_or_else(|| panic!("the note's field isn't drawn under the file at {size:?}"));
        let section = note_section(&rt);
        let shrunk = rect_of(&rt, DOCUMENT).expect("the file stays open");
        assert!(
            (open[3] - shrunk[3] - (section[3] + parts::COMPOSER_GAP)).abs() < 0.5,
            "at {size:?} the file went from {} to {} points high for a note section {} high",
            open[3],
            shrunk[3],
            section[3]
        );
        let send = rect_of(&rt, keep::KEEP_SEND).expect("Park for later in the foot");
        assert!(
            bottom(section) <= send[1] && bottom(field) <= size.1,
            "at {size:?} the note's section ends at {}, under the foot's Park for later at {}",
            bottom(section),
            send[1]
        );
        if two {
            assert!(
                (section[0] - shrunk[0]).abs() < 0.5 && section[1] >= bottom(shrunk) - 0.5,
                "the note's section at {section:?} isn't under the file at {shrunk:?}"
            );
        }
        assert!(sent.borrow().is_empty(), "the note step sent something");
    }
}

#[test]
fn waiting_controls_asks_park_for_later_with_a_note() {
    let (mut rt, sent, id) = live(None, vec![]);
    click(&mut rt, keep::KEEP);
    typed(&mut rt, NOTE_WITH);
    rt.update(|_, tx| crate::ui::focus(tx, keep::KEEP_SEND));
    settle(&mut rt, 3);
    let seen = crate::test_support::waiting::observe(
        &mut rt,
        keep::KEEP_SEND,
        |_| !sent.borrow().is_empty(),
        |rt| {
            rt.update(|s, _| {
                let keep = Keep::with_note(NOTE_WITH);
                let result = ask_keep::outcome(&keep, recorded(samples::KEEP_WITH_NOTE));
                s.data.keep_replies.push(crate::source::KeepReply {
                    from: crate::source::reach::WritePlace::Here,
                    edition: s.data.asks.edition_of(&id),
                    ask: id.clone(),
                    result,
                });
            })
        },
        |rt| kept(rt, &id).is_some() && !in_note_step(rt),
    );
    assert!(
        seen.while_waiting().is_empty(),
        "{:?}",
        seen.while_waiting()
    );
    assert_eq!(seen.focus_problem(), None);
    assert_eq!(*sent.borrow(), [request(samples::KEEP_WITH_NOTE, &id)]);
}

/// Park for later opens the note step, which offers only Cancel and Keep
/// for later, and Return in the note keeps the question with it: once,
/// through the gate, as Prefrontal recorded the request. The question stays
/// open and says it is kept, and the foot offers Unpark.
#[test]
fn keeping_with_a_note_sends_it_once_and_shows_the_question_kept() {
    let (mut rt, sent, id) = live(None, vec![samples::KEEP_WITH_NOTE]);
    assert!(rect_of(&rt, keep::STOP).is_none());
    click(&mut rt, keep::KEEP);
    assert!(in_note_step(&rt), "Park for later opened no note");
    assert!(sent.borrow().is_empty(), "opening the note sent something");
    assert!(
        rect_of(&rt, "dismiss").is_none(),
        "the note step offers Dismiss"
    );
    assert!(rect_of(&rt, keep::KEEP_CANCEL).is_some());
    assert!(top_of(&rt, rules::KEEP_HINT).is_some(), "Return's hint");
    typed(&mut rt, NOTE_WITH);
    crate::gate::take_authorized();
    enter(&mut rt);
    assert_eq!(
        crate::gate::take_authorized(),
        [answer::keeping(&id, &Keep::with_note(NOTE_WITH))]
    );
    assert_eq!(*sent.borrow(), [request(samples::KEEP_WITH_NOTE, &id)]);
    assert_eq!(
        kept(&rt, &id).and_then(|kept| kept.note).as_deref(),
        Some(NOTE_WITH)
    );
    assert!(!in_note_step(&rt), "the note step stayed open");
    assert!(
        top_of(&rt, &format!("Parked for later \u{b7} {NOTE_WITH}")).is_some(),
        "the question doesn't say it is kept"
    );
    assert!(rect_of(&rt, keep::STOP).is_some() && rect_of(&rt, keep::KEEP).is_none());
    assert!(rect_of(&rt, "dismiss").is_some());
    assert!(
        rect_of(&rt, &question_box()).is_some(),
        "the question box didn't come back once the question was parked"
    );
    settle(&mut rt, 10);
    assert_eq!(sent.borrow().len(), 1, "a keep went again on its own");
}

/// k opens the note step from the keyboard, and Return with nothing
/// written keeps the question without a note, which the request leaves out.
/// The reply reaches the question also while the person looks at something
/// else over it, and the note step ends.
#[test]
fn a_reply_that_comes_under_another_dialog_ends_the_note_step() {
    let (mut rt, sent, id) = live(None, vec![]);
    click(&mut rt, keep::KEEP);
    typed(&mut rt, NOTE_WITH);
    enter(&mut rt);
    assert_eq!(sent.borrow().len(), 1);
    let ask = id.clone();
    rt.update(move |s, _| {
        let cover = Dialog::SettingsProtection("cover".into());
        s.cover_with_reader(s.windows.first_id(), cover, None);
        let keep = Keep::Keep {
            note: Some(NOTE_WITH.into()),
        };
        let result = ask_keep::outcome(&keep, recorded(samples::KEEP_WITH_NOTE));
        s.data.keep_replies.push(crate::source::KeepReply {
            from: crate::source::reach::WritePlace::Here,
            edition: s.data.asks.edition_of(&ask),
            ask,
            result,
        });
    });
    settle(&mut rt, 2);
    rt.update(|s, _| s.close_dialog(s.windows.first_id()));
    settle(&mut rt, 3);
    assert!(kept(&rt, &id).is_some());
    assert!(!in_note_step(&rt), "the note step stayed open");
    match &*rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => assert!(!opened.keep.sending, "it waits for good"),
        _ => panic!("the question is open"),
    }
}

#[test]
fn keeping_without_a_note_from_the_keyboard_leaves_the_note_out() {
    let (mut rt, sent, id) = live(None, vec![samples::KEEP_WITHOUT_NOTE]);
    key(&mut rt, Key::Text("k".into()));
    assert!(in_note_step(&rt), "k opened no note");
    assert!(sent.borrow().is_empty());
    crate::gate::take_authorized();
    enter(&mut rt);
    assert_eq!(
        crate::gate::take_authorized(),
        [answer::keeping(&id, &Keep::Keep { note: None })]
    );
    assert_eq!(*sent.borrow(), [request(samples::KEEP_WITHOUT_NOTE, &id)]);
    assert_eq!(
        kept(&rt, &id),
        Some(KeptForLater {
            note: None,
            at: None
        })
    );
    assert!(top_of(&rt, "Parked for later").is_some());
}

/// Esc in the note leaves the note step and keeps the dialog open, sending
/// nothing.
#[test]
fn esc_in_the_note_cancels_keeping() {
    let (mut rt, sent, id) = live(None, vec![]);
    key(&mut rt, Key::Text("k".into()));
    typed(&mut rt, "Later");
    key(&mut rt, Key::Escape);
    assert!(!in_note_step(&rt));
    assert!(
        rt.state.windows.first().dialog.is_some(),
        "Esc closed the dialog"
    );
    assert!(sent.borrow().is_empty());
    assert_eq!(kept(&rt, &id), None);
}

/// Unpark on a kept question clears the mark, once, through the
/// gate, as Prefrontal recorded the request; Park for later comes back.
#[test]
fn stopping_clears_the_mark_and_offers_keep_for_later_again() {
    let (mut rt, sent, id) = live(
        Some(KeptForLater {
            note: Some(NOTE_WITH.into()),
            at: None,
        }),
        vec![samples::CLEAR],
    );
    assert!(rect_of(&rt, keep::KEEP).is_none());
    crate::gate::take_authorized();
    click(&mut rt, keep::STOP);
    assert_eq!(
        crate::gate::take_authorized(),
        [answer::keeping(&id, &Keep::Stop)]
    );
    assert_eq!(*sent.borrow(), [request(samples::CLEAR, &id)]);
    assert_eq!(kept(&rt, &id), None);
    assert!(rect_of(&rt, keep::KEEP).is_some() && rect_of(&rt, keep::STOP).is_none());
    assert!(top_of(&rt, "Parked for later").is_none());
    settle(&mut rt, 10);
    assert_eq!(sent.borrow().len(), 1, "a stop went again on its own");
}

/// A refusal says why in plain words and leaves the note as written; only
/// the person's next press sends again.
#[test]
fn a_refusal_shows_in_plain_words_and_only_a_press_sends_again() {
    let (mut rt, sent, id) = live(
        None,
        vec![samples::REFUSED_NOT_USER, samples::KEEP_WITH_NOTE],
    );
    key(&mut rt, Key::Text("k".into()));
    typed(&mut rt, NOTE_WITH);
    enter(&mut rt);
    assert!(
        top_of(&rt, ask_keep::NOT_USER).is_some(),
        "the refusal isn't shown"
    );
    assert!(in_note_step(&rt), "a refusal lost the note");
    assert_eq!(kept(&rt, &id), None);
    settle(&mut rt, 10);
    assert_eq!(
        sent.borrow().len(),
        1,
        "a refused keep went again on its own"
    );
    click(&mut rt, keep::KEEP_SEND);
    assert_eq!(sent.borrow().len(), 2);
    assert!(kept(&rt, &id).is_some());
}

/// The title bar's count of asks leaves out a question the person kept for
/// later, though the question stays listed.
#[test]
fn the_title_bars_count_leaves_a_kept_question_out() {
    let mut rt = window_of((1728., 1080.));
    let shown = |rt: &Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("asks") && !e.exiting)
            .and_then(|e| e.label)
    };
    let count = rt.state.model.asks_total();
    assert!(count > 1);
    let label = alfonso_core::panes::approvals_panel::ask_label;
    assert_eq!(shown(&rt), Some(label(count)));
    rt.update(|s, _| {
        let ask = s
            .model
            .asks
            .iter_mut()
            .find(|ask| ask.kind == AskKind::Ask)
            .expect("the sample holds a question");
        ask.kept = Some(KeptForLater {
            note: None,
            at: None,
        });
    });
    settle(&mut rt, 3);
    assert_eq!(shown(&rt), Some(label(count - 1)));
}

/// Prefrontal's recorded exchanges for keeping a question for later.
mod samples {
    pub(super) const KEEP_WITH_NOTE: &str =
        include_str!("../../../fixtures/ask-keep-for-later-v1/keep-with-note.json");
    pub(super) const KEEP_WITHOUT_NOTE: &str =
        include_str!("../../../fixtures/ask-keep-for-later-v1/keep-without-note.json");
    pub(super) const CLEAR: &str =
        include_str!("../../../fixtures/ask-keep-for-later-v1/clear.json");
    pub(super) const REFUSED_NOT_USER: &str =
        include_str!("../../../fixtures/ask-keep-for-later-v1/refused-not-user.json");
}
