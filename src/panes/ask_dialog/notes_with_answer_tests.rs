//! Window tests of the notes that go with an answer: the order of the
//! calls, what a round that isn't taken leaves, and what the person is told.
//! Nothing here reaches a module: stand-ins take the rounds and the answers
//! as they would go and answer them, or hold a round back.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

use alfonso_core::drafts::notes_key;
use alfonso_core::gate::Gate;
use alfonso_core::model::{Attached, Attachment, FileVersion, Source, ThreadEntry};
use alfonso_core::panes::ask_dialog::notes_with_answer as rules;
use alfonso_core::wire::asks::Refused;
use alfonso_core::wire::notes::Notes;
use alfonso_core::wire::reviews::{Kind, NotSent, Sent, Subject};
use rune::{Key, Runtime};
use serde_json::Value;

use super::answer_tests::{list_asks, physical, physical_chord, write};
use super::*;
use crate::dialog::one_holder::By;
use crate::panes::document::notes as documents;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::screen_tests::{click, rect_of, settle, top_of, window_of};
use crate::source::DocumentNotesReply;
use crate::state::FIRST;
use crate::{AskScene, ask_scene};

/// The stored copies of the question's two documents.
const FILES: [&str; 2] = ["art_first", "art_second"];
const TWO_GO: &str = "2 notes go with your answer";
const NOT_YET: &str = rules::NOT_YET;

/// One request, as it would leave.
#[derive(Clone, Debug)]
enum Left {
    /// A round: the document, the words of its notes and its send id.
    Round {
        key: String,
        words: Vec<String>,
        send: String,
    },
    Answer(Value),
}

type Answered = Result<Option<Vec<ThreadEntry>>, Refused>;

struct Rig {
    rt: Runtime<App>,
    left: Rc<RefCell<Vec<Left>>>,
    id: String,
}

fn taken() -> Result<Sent, NotSent> {
    Ok(Sent {
        review: "rv_1".into(),
        notes: Default::default(),
        replies: Vec::new(),
        states: Vec::new(),
        round: Some(1),
        replayed: false,
        detail: None,
    })
}

fn key(id: &str, file: usize) -> String {
    notes_key(&subject(id, file), None)
}

fn subject(id: &str, file: usize) -> Subject {
    Subject::Artifact {
        artifact: FILES[file].into(),
        ask: id.into(),
        sha256: "a".repeat(64),
    }
}

impl Rig {
    /// A live window on `scene`'s question, which carries two documents.
    /// The first holds a note for each of `first`, the second for each of
    /// `second`. The rounds are answered by `rounds` in turn, the answers
    /// by `answers` and then as taken.
    fn new(
        scene: AskScene,
        [first, second]: [&[&str]; 2],
        rounds: Vec<Result<Sent, NotSent>>,
        answers: Vec<Answered>,
    ) -> Self {
        Self::over(
            window_of((1400., 900.)),
            scene,
            [first, second],
            rounds,
            answers,
        )
    }

    /// [`Self::new`] in the first window of `rt`.
    fn over(
        mut rt: Runtime<App>,
        scene: AskScene,
        [first, second]: [&[&str]; 2],
        rounds: Vec<Result<Sent, NotSent>>,
        answers: Vec<Answered>,
    ) -> Self {
        let left: Rc<RefCell<Vec<Left>>> = Rc::default();
        let (round_log, answer_log) = (left.clone(), left.clone());
        let mut rounds = VecDeque::from(rounds);
        let mut answers = VecDeque::from(answers);
        let id = Rc::new(RefCell::new(String::new()));
        let found = id.clone();
        rt.update(move |s, _| {
            ask_scene(s, scene);
            let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
                panic!("the scene opens a question")
            };
            let id = opened.id.clone();
            let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
            ask.attachments = FILES
                .iter()
                .enumerate()
                .map(|(index, artifact)| Attachment {
                    index,
                    title: format!("{artifact}.md"),
                    what: Attached::File {
                        artifact: (*artifact).into(),
                        mime: Some("text/markdown".into()),
                        bytes: Some(637),
                        source_path: None,
                        attached_at_ms: None,
                        earlier: Vec::new(),
                    },
                })
                .collect();
            s.close_dialog(FIRST);
            list_asks(s);
            open(s, By::Itself(s.windows.first_id()), &id);
            s.model.source = Source::Live;
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            for (file, texts) in [first, second].into_iter().enumerate() {
                let mut notes = Notes::new(subject(&id, file));
                for text in texts {
                    let note = notes.add(Kind::Comment, None);
                    notes.edit(&note, Some((*text).to_owned()), None);
                }
                s.drafts.set_notes(&key(&id, file), notes);
            }
            documents::answer_rounds(
                s,
                Box::new(move |operation, _, bytes| {
                    let params = &serde_json::from_slice::<Value>(&bytes).unwrap()["params"];
                    let words = params["notes"].as_array().unwrap().iter();
                    round_log.borrow_mut().push(Left::Round {
                        key: operation.target.clone(),
                        words: words
                            .map(|note| note["text"].as_str().unwrap().to_owned())
                            .collect(),
                        send: params["sendId"].as_str().unwrap().to_owned(),
                    });
                    rounds.pop_front().expect("an unexpected round left")
                }),
            );
            s.panes.ask_dialog.wire = Some(Box::new(move |_, send| {
                send.call_started = true;
                answer_log
                    .borrow_mut()
                    .push(Left::Answer(send.params.clone()));
                Some(answers.pop_front().unwrap_or(Ok(None)))
            }));
            *found.borrow_mut() = id;
        });
        settle(&mut rt, 3);
        let id = id.borrow().clone();
        Self { rt, left, id }
    }

    /// The question in words of the person's own, with two notes on its
    /// first document.
    fn plain(rounds: Vec<Result<Sent, NotSent>>, answers: Vec<Answered>) -> Self {
        let mut rig = Self::new(AskScene::Plain, [&["One.", "Two."], &[]], rounds, answers);
        write(&mut rig.rt, ANSWER, "Yes, print it.");
        rig
    }

    /// What left so far, a letter for each: a round of the first (a) or the
    /// second (b) document, or the answer (!).
    fn order(&self) -> String {
        self.left
            .borrow()
            .iter()
            .map(|left| match left {
                Left::Round { key: sent, .. } if *sent == key(&self.id, 0) => 'a',
                Left::Round { .. } => 'b',
                Left::Answer(_) => '!',
            })
            .collect()
    }

    fn rounds(&self) -> Vec<(Vec<String>, String)> {
        self.left
            .borrow()
            .iter()
            .filter_map(|left| match left {
                Left::Round { words, send, .. } => Some((words.clone(), send.clone())),
                Left::Answer(_) => None,
            })
            .collect()
    }

    fn answer(&self) -> Option<Value> {
        self.left.borrow().iter().find_map(|left| match left {
            Left::Answer(params) => Some(params.clone()),
            Left::Round { .. } => None,
        })
    }

    /// Presses the button that sends the person's own words, well after any
    /// press before it.
    fn send(&mut self) {
        self.press(&format!("{OWN_WORDS}-send"));
    }

    fn press(&mut self, key: &str) {
        self.rt.frame(1.);
        let rect = rect_of(&self.rt, key).unwrap_or_else(|| panic!("no {key}"));
        click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
    }

    /// Time passing on the window's clock.
    fn pass(&mut self, seconds: f64) {
        self.rt.frame(seconds);
        settle(&mut self.rt, 2);
    }

    fn says(&self, words: &str) -> bool {
        top_of(&self.rt, words).is_some()
    }

    /// Whether a screen reader calls a control `label`.
    fn named(&self, label: &str) -> bool {
        self.rt
            .elements()
            .iter()
            .any(|element| element.label.as_deref() == Some(label) && !element.exiting)
    }

    fn close(&mut self) {
        self.rt.update(|s, _| s.close_dialog(FIRST));
        settle(&mut self.rt, 3);
    }

    fn open(&mut self) {
        let id = self.id.clone();
        self.rt.update(move |s, _| {
            assert!(super::open(s, By::Itself(s.windows.first_id()), &id));
        });
        settle(&mut self.rt, 3);
    }

    fn is_open(&self) -> bool {
        matches!(&*self.rt.state.windows.first().dialog, Some(Dialog::Ask(_)))
    }

    fn listed(&self) -> bool {
        let asks = &self.rt.state.model.asks;
        asks.iter().any(|ask| ask.id == self.id)
    }

    fn notes(&self, file: usize) -> Option<&Notes> {
        self.rt.state.drafts.notes(&key(&self.id, file))
    }

    /// Adds a note to a document's drafts, as the reader does.
    fn add_note(&mut self, file: usize, text: &'static str) {
        let (key, subject) = (key(&self.id, file), subject(&self.id, file));
        self.rt.update(move |s, _| {
            assert!(documents::change_drafts(
                s,
                FIRST,
                &key,
                &subject,
                |notes| {
                    let id = notes.add(Kind::Comment, None);
                    notes.edit(&id, Some(text.into()), None)
                }
            ));
        });
        settle(&mut self.rt, 2);
    }

    /// The Fonso changes the question's documents, which `change` does to
    /// the list of them, and the question is opened again.
    fn revise(&mut self, change: impl FnOnce(&mut Vec<Attachment>) + 'static) {
        self.close();
        self.revise_open(change);
        self.open();
    }

    /// The same while the question stays open.
    fn revise_open(&mut self, change: impl FnOnce(&mut Vec<Attachment>) + 'static) {
        let id = self.id.clone();
        self.rt.update(move |s, _| {
            let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
            change(&mut ask.attachments);
            // Nothing said since keeps the documents' rows in sight.
            ask.thread.clear();
            list_asks(s);
        });
        settle(&mut self.rt, 3);
    }

    /// The stored copy of the file shown beside the question.
    fn reading(&self) -> Option<&str> {
        match &*self.rt.state.windows.first().dialog {
            Some(Dialog::Ask(opened)) => match &opened.document.as_ref()?.original {
                Document::Attachment { artifact, .. } => Some(artifact),
                _ => None,
            },
            _ => None,
        }
    }

    fn hold_rounds(&mut self, hold: bool) {
        self.rt.update(move |s, _| documents::hold_rounds(s, hold));
    }

    fn land_rounds(&mut self) {
        self.rt.update(|s, _| documents::land_held_rounds(s));
        settle(&mut self.rt, 3);
    }
}

fn refused(reason: &str) -> Answered {
    Err(Refused {
        answered: true,
        ..Refused::new(reason)
    })
}

#[test]
fn one_press_sends_each_documents_notes_in_order_and_then_the_answer() {
    let mut rig = Rig::new(
        AskScene::Plain,
        [&["One."], &["Two.", " "]],
        vec![taken(), taken()],
        vec![],
    );
    write(&mut rig.rt, ANSWER, "Yes, print it.");
    assert!(rig.says(TWO_GO), "both documents count together");
    assert!(rig.says(" \u{b7} 1 note not sent"));
    assert!(rig.says("1 note can\u{2019}t be sent"));
    assert!(rig.named("Send answer with 2 notes"));
    rig.send();
    assert_eq!(rig.order(), "ab!");
    assert_eq!(rig.rounds()[0].0, ["One."]);
    assert_eq!(rig.rounds()[1].0, ["Two."], "the empty note stays behind");
    let answer = rig.answer().unwrap();
    assert_eq!(answer["answer"], "Yes, print it.");
    let operation = rig.rt.state.panes.ask_dialog.last_answer_operation.clone();
    let operation = operation.unwrap();
    assert_eq!(operation.kind, rules::KIND);
    assert_eq!(
        operation.choice,
        format!(
            "{}: 1 note\n{}: 1 note\n\nYes, print it.",
            key(&rig.id, 0),
            key(&rig.id, 1)
        )
    );
    assert!(!rig.is_open() && !rig.listed());
    assert!(rig.notes(0).is_none());
    assert_eq!(rig.notes(1).unwrap().drafts.len(), 1);
}

#[test]
fn a_question_without_unsent_notes_sends_exactly_what_it_sent_before() {
    let mut rig = Rig::new(AskScene::Plain, [&[], &[" "]], vec![], vec![]);
    write(&mut rig.rt, ANSWER, "Yes, print it.");
    assert!(rig.named("Send answer"));
    assert!(rect_of(&rig.rt, notes_line::LINE).is_none());
    rig.send();
    assert_eq!(rig.order(), "!");
    let sent = rig.answer().unwrap();
    let at = sent["answeredAt"].as_i64().unwrap();
    let words = "Yes, print it.";
    let today = alfonso_core::wire::asks::checked_answer_params(&rig.id, words, 1, at);
    assert_eq!(sent, today);
    let operation = rig.rt.state.panes.ask_dialog.last_answer_operation.clone();
    assert_eq!(
        operation.unwrap(),
        answer::answering(&rig.id, "Yes, print it.")
    );
}

/// A round whose reply was lost leaves the answer unsent, and since it may
/// have arrived, it goes again under its first send id.
#[test]
fn a_lost_round_keeps_the_answer_and_the_next_press_repeats_it() {
    let lost = Err(NotSent::Unknown("timed out".into()));
    let mut rig = Rig::plain(vec![lost, taken()], vec![]);
    rig.send();
    assert_eq!(rig.order(), "a", "the answer waited for its notes");
    assert!(rig.says(NOT_YET));
    assert!(rig.listed());
    assert_eq!(
        rig.rt.state.panes.ask_dialog.written(&rig.id, ANSWER),
        "Yes, print it."
    );
    assert!(rig.named("Send answer with 2 notes"));
    rig.send();
    assert_eq!(rig.order(), "aa!");
    let rounds = rig.rounds();
    assert_eq!(rounds[0], rounds[1], "the same notes under the same id");
}

#[test]
fn a_busy_service_sends_no_answer_and_offers_to_answer_without_the_notes() {
    let busy = Err(NotSent::NotNow("Busy.".into()));
    let mut rig = Rig::plain(vec![busy], vec![]);
    assert!(
        rect_of(&rig.rt, notes_line::WITHOUT).is_none(),
        "never offered before a try"
    );
    rig.send();
    assert_eq!(rig.order(), "a");
    assert!(rig.says(NOT_YET));
    rig.press(notes_line::WITHOUT);
    assert_eq!(rig.order(), "a", "the choice itself sends nothing");
    assert!(rig.says(rules::WITHOUT));
    assert!(rect_of(&rig.rt, notes_line::WITHOUT).is_none());
    assert!(rig.named("Send answer"));
    assert!(
        rig.says(" \u{b7} 2 notes not sent"),
        "the row goes on saying so"
    );
    rig.send();
    assert_eq!(rig.order(), "a!");
    assert_eq!(rig.notes(0).unwrap().drafts.len(), 2);
}

#[test]
fn answering_without_the_notes_ends_with_a_change_of_them_and_with_the_dialog() {
    let busy = || Err(NotSent::NotNow("Busy.".into()));
    let mut rig = Rig::plain(vec![busy(), busy()], vec![]);
    rig.send();
    rig.press(notes_line::WITHOUT);
    rig.add_note(1, "Three.");
    assert!(!rig.says(rules::WITHOUT));
    assert!(rig.named("Send answer with 3 notes"));
    rig.send();
    assert_eq!(rig.order(), "aa");
    rig.press(notes_line::WITHOUT);
    assert!(rig.says(rules::WITHOUT));
    rig.close();
    rig.open();
    assert!(!rig.says(rules::WITHOUT));
    assert!(rig.says("3 notes go with your answer"));
}

/// The refusal's reason shows, and the next press sends the answer alone.
#[test]
fn a_refused_round_says_why_and_the_next_answer_goes_without_the_notes() {
    let refusal = NotSent::RefusedItem {
        part: "notes".into(),
        index: 0,
        code: "too_large".into(),
        reason: "A note is too long.".into(),
    };
    let mut rig = Rig::plain(vec![Err(refusal)], vec![]);
    rig.send();
    assert_eq!(rig.order(), "a");
    assert!(rig.says("A note is too long. Your answer goes without these notes."));
    assert!(rect_of(&rig.rt, notes_line::WITHOUT).is_none());
    assert!(rig.named("Send answer"));
    rig.send();
    assert_eq!(rig.order(), "a!");
    assert_eq!(rig.notes(0).unwrap().drafts.len(), 2);
}

/// A computer the Fonso moved away from doesn't know its reviews. The round
/// is kept as it was built, and the next press sends it to the computer the
/// Fonso lives on. Nothing is given up while that one can't be asked whether
/// the review is really gone.
#[test]
fn a_round_refused_for_a_move_goes_to_the_new_computer_on_the_next_press() {
    use crate::source::reach::{WritePlace, scene_link};
    use alfonso_core::wire::bindings::LinkAnswer;
    let unknown = || Err(NotSent::NoReview("This review is gone.".into()));
    let mut rig = Rig::plain(vec![unknown(), unknown()], vec![]);
    let first = key(&rig.id, 0);
    rig.hold_rounds(true);
    rig.send();
    let sent_to = |rig: &Rig| documents::sent_to(&rig.rt.state, &first);
    assert_eq!(sent_to(&rig), Some(WritePlace::Here));
    let id = rig.id.clone();
    let moves = move |s: &mut App| {
        let ask = s.model.asks.iter().find(|ask| ask.id == id).unwrap();
        let agent = ask.agent.clone();
        s.data.scene_paired("shed");
        let link = |_: &str| LinkAnswer::Ready(scene_link());
        s.data.bindings.resolve(&agent, Some("shed"), link);
    };
    rig.rt.update(move |s, _| moves(s));
    rig.land_rounds();
    assert_eq!(rig.order(), "a", "the same press sends nothing elsewhere");
    assert!(rig.says(NOT_YET));
    assert!(rig.notes(0).unwrap().round.is_some());

    rig.send();
    assert_eq!(rig.order(), "aa");
    let there = sent_to(&rig).unwrap();
    assert_eq!(there.fingerprint(), Some("shed"));
    assert_eq!(rig.rounds()[0], rig.rounds()[1], "under the same send id");
    rig.land_rounds();
    assert_eq!(rig.order(), "aa", "no answer goes without the notes");
    assert!(!rig.says("Your answer goes without these notes."));
    assert!(rig.notes(0).unwrap().round.is_some());
}

/// The question says that the notes went and the answer didn't.
#[test]
fn notes_that_went_before_a_refused_answer_are_not_sent_again() {
    let mut rig = Rig::plain(vec![taken()], vec![refused("Not accepted.")]);
    rig.send();
    assert_eq!(rig.order(), "a!");
    assert!(rig.says(rules::NOTES_SENT));
    assert!(rig.says("Not accepted."));
    assert!(rig.named("Send answer"));
    rig.send();
    assert_eq!(rig.order(), "a!!");
    assert!(!rig.listed());
}

/// With no reply the answer may have arrived. The question says so on the
/// kept answer, and nothing under it says that it isn't sent.
#[test]
fn notes_that_went_before_a_lost_answer_say_nothing_of_the_answer() {
    let lost = Refused {
        maybe_sent: true,
        ..Refused::new("Agent Coordination didn\u{2019}t answer in time.")
    };
    let mut rig = Rig::plain(vec![taken()], vec![Err(lost)]);
    rig.send();
    assert_eq!(rig.order(), "a!");
    assert!(rig.says(answer::RETRY_DRAFT));
    assert!(rig.says("Your notes are sent."));
    assert!(!rig.says(rules::NOTES_SENT));
}

#[test]
fn the_second_documents_failure_stops_the_answer_and_the_first_stays_sent() {
    let lost = Err(NotSent::Unknown("timed out".into()));
    let mut rig = Rig::new(
        AskScene::Plain,
        [&["One."], &["Two."]],
        vec![taken(), lost, taken()],
        vec![],
    );
    write(&mut rig.rt, ANSWER, "Yes, print it.");
    rig.send();
    assert_eq!(rig.order(), "ab");
    assert!(rig.says(NOT_YET));
    assert!(rig.named("Send answer with 1 note"));
    rig.send();
    assert_eq!(rig.order(), "abb!", "the first document's notes went once");
}

/// While a round is out, the question says that it sends and nothing can be
/// pressed twice; what is written meanwhile stays behind; and closing the
/// dialog loses nothing.
#[test]
fn the_answer_goes_after_the_dialog_closed() {
    let mut rig = Rig::plain(vec![taken()], vec![]);
    rig.hold_rounds(true);
    rig.send();
    assert_eq!(rig.order(), "a");
    assert!(rig.says(TWO_GO));
    assert!(rig.named(answer::SENDING_ANSWER_LABEL));
    assert!(documents::sending(&rig.rt.state, &key(&rig.id, 0)));
    rig.add_note(0, "Written later.");
    rig.close();
    rig.open();
    assert!(
        rig.named(answer::SENDING_ANSWER_LABEL),
        "opened again, it still sends"
    );
    assert!(!send::can_act(&rig.rt.state, FIRST));
    rig.close();
    rig.land_rounds();
    assert_eq!(rig.order(), "a!");
    assert_eq!(rig.answer().unwrap()["answer"], "Yes, print it.");
    assert!(!rig.listed());
    assert_eq!(rig.notes(0).unwrap().drafts[0].text, "Written later.");
    assert!(!documents::sending(&rig.rt.state, &key(&rig.id, 0)));
}

#[test]
fn a_failure_with_no_dialog_open_shows_when_the_question_is_opened() {
    let busy = Err(NotSent::NotNow("Busy.".into()));
    let mut rig = Rig::plain(vec![busy], vec![]);
    rig.hold_rounds(true);
    rig.send();
    rig.close();
    rig.land_rounds();
    assert_eq!(rig.order(), "a");
    assert!(rig.listed());
    rig.open();
    assert!(rig.says(NOT_YET));
    assert!(rect_of(&rig.rt, notes_line::WITHOUT).is_some());

    let mut rig = Rig::plain(vec![taken()], vec![refused("Not accepted.")]);
    rig.hold_rounds(true);
    rig.send();
    rig.close();
    rig.land_rounds();
    assert_eq!(rig.order(), "a!");
    rig.open();
    assert!(rig.says(rules::NOTES_SENT));
    assert!(rig.says("Not accepted."));
}

#[test]
fn a_round_without_an_answer_gives_the_answer_back_after_a_minute() {
    let mut rig = Rig::plain(vec![taken()], vec![]);
    rig.hold_rounds(true);
    rig.send();
    rig.pass(59.);
    assert!(!rig.says(NOT_YET));
    rig.pass(1.5);
    assert!(rig.says(NOT_YET));
    assert_eq!(rig.order(), "a");
    // Its receipt still settles the notes, and nothing goes by itself.
    rig.land_rounds();
    assert_eq!(rig.order(), "a");
    assert!(rig.notes(0).is_none());
    assert!(rig.says(rules::NOTES_SENT));
    rig.send();
    assert_eq!(rig.order(), "a!");
}

/// A window opened later has a younger clock than the first one, whose poll
/// looks at every answer on its way. The first window must not count the
/// minute that the notes have on its own clock, where it is long over.
#[test]
fn an_answer_from_a_second_window_waits_for_its_notes() {
    let (rt, b) = two_windows();
    let mut rig = Rig::over(rt, AskScene::Plain, [&["One."], &[]], vec![taken()], vec![]);
    write(&mut rig.rt, ANSWER, "Yes, print it.");
    rig.close();
    rig.pass(90.);
    rig.hold_rounds(true);
    let id = rig.id.clone();
    in_window(&mut rig.rt, &b, move |s, tx| {
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        assert!(super::open(s, By::Press(tx), &id));
    });
    rig.rt
        .with_window(&b, |window| {
            settle(window, 3);
            window.frame(1.);
            let send = rect_of(window, &format!("{OWN_WORDS}-send")).expect("Send");
            click(window, send);
            settle(window, 3);
        })
        .expect("the second window is open");
    assert_eq!(rig.order(), "a");

    // The first window's poll, while the round is out.
    settle(&mut rig.rt, 3);
    rig.land_rounds();
    assert_eq!(rig.order(), "a!", "the answer followed its notes");
    assert!(!rig.listed());
}

/// A lookup that answers after the chain gave up starts no round.
#[test]
fn a_late_lookup_sends_nothing() {
    let mut rig = Rig::plain(vec![taken()], vec![]);
    rig.rt.update(|s, _| documents::hold_lookup(s));
    rig.send();
    let place = documents::held_lookup(&rig.rt.state).unwrap();
    rig.pass(61.);
    assert!(rig.says(NOT_YET));
    assert!(!rig.notes(0).unwrap().in_flight("d1"), "back to editing");
    let key = key(&rig.id, 0);
    rig.rt.update(move |s, _| {
        s.data.document_notes.push(DocumentNotesReply::Found {
            key,
            for_send: Some(place),
            result: Ok(None),
        });
        s.wake_for_poll();
    });
    settle(&mut rig.rt, 3);
    assert_eq!(rig.order(), "");
    rig.send();
    assert_eq!(rig.order(), "a!");
}

#[test]
fn a_question_that_changed_meanwhile_gets_no_answer() {
    for gone in [false, true] {
        let mut rig = Rig::plain(vec![taken()], vec![]);
        rig.hold_rounds(true);
        rig.send();
        let id = rig.id.clone();
        rig.rt.update(move |s, _| {
            if gone {
                s.model.asks.retain(|ask| ask.id != id);
            } else {
                let ask = s.model.asks.iter_mut().find(|ask| ask.id == id).unwrap();
                ask.q = "May it go out tomorrow instead?".into();
            }
            list_asks(s);
        });
        settle(&mut rig.rt, 3);
        rig.land_rounds();
        assert_eq!(rig.order(), "a", "gone: {gone}");
        assert!(rig.rt.state.drafts.notes(&key(&rig.id, 0)).is_none());
        assert!(!documents::sending(&rig.rt.state, &key(&rig.id, 0)));
        if gone {
            assert!(rig.says(alfonso_core::panes::ask_dialog::NO_LONGER_WAITING));
        } else {
            assert!(send::can_act(&rig.rt.state, FIRST));
        }
    }
}

/// The notes already on their way from the document's margin count, and
/// their receipt is waited for; one written since goes in a round of its own.
#[test]
fn a_round_from_the_margin_is_waited_for() {
    let mut rig = Rig::plain(vec![taken(), taken()], vec![]);
    let first = key(&rig.id, 0);
    rig.hold_rounds(true);
    let from_margin = first.clone();
    rig.rt.update(move |s, _| {
        documents::with_answer::freeze(s, FIRST, &from_margin);
        let two = alfonso_core::wire::notes::Waiting {
            notes: 2,
            ..Default::default()
        };
        documents::with_answer::start(s, FIRST, &from_margin, two);
    });
    settle(&mut rig.rt, 2);
    assert_eq!(rig.order(), "a");
    rig.add_note(0, "Three.");
    assert!(rig.says("3 notes go with your answer"));
    rig.send();
    assert_eq!(rig.order(), "a", "the round out is not sent again");
    rig.hold_rounds(false);
    rig.land_rounds();
    assert_eq!(rig.order(), "aa!");
    assert_eq!(rig.rounds()[1].0, ["Three."]);
    assert!(rig.notes(0).is_none());
}

#[test]
fn an_option_names_the_notes_on_its_second_press_and_moves_nothing() {
    let mut rig = Rig::new(
        AskScene::Plain,
        [&["One.", "Two."], &[]],
        vec![taken()],
        vec![],
    );
    let label = {
        let asks = &rig.rt.state.model.asks;
        let ask = asks.iter().find(|ask| ask.id == rig.id).unwrap();
        ask.options[0].label.clone()
    };
    physical(&mut rig.rt, Key::Text("1".into()));
    assert!(rig.says("Press again to answer with 2 notes"));
    assert_eq!(rig.order(), "", "the first press only readies it");
    physical(&mut rig.rt, Key::Text("1".into()));
    assert_eq!(rig.order(), "a!");
    assert_eq!(rig.answer().unwrap()["answer"], label);
}

/// Both facts stand on the readied option: the notes go, the typed answer
/// doesn't. Neither is lost.
#[test]
fn an_option_names_the_notes_that_go_and_the_text_that_stays() {
    let mut rig = Rig::plain(vec![taken()], vec![]);
    physical(&mut rig.rt, Key::Text("1".into()));
    assert!(rig.says("Press again to answer with 2 notes, not your text"));
    physical(&mut rig.rt, Key::Text("1".into()));
    settle(&mut rig.rt, 3);
    assert_eq!(rig.order(), "a!");
    let kept = rig.rt.state.drafts.ask_writing(&rig.id);
    assert_eq!(kept.as_deref(), Some("Yes, print it."));
}

/// The line comes and goes under everything that answers.
#[test]
fn the_line_moves_neither_the_options_nor_the_box() {
    let rig = Rig::new(AskScene::Plain, [&["One.", "Two."], &[]], vec![], vec![]);
    let bare = Rig::new(AskScene::Plain, [&[], &[]], vec![], vec![]);
    let field = format!("{OWN_WORDS}-send");
    for key in [
        "option-1",
        "option-2",
        &field,
        "attachment-0",
        "attachment-1",
    ] {
        assert_eq!(rect_of(&rig.rt, key), rect_of(&bare.rt, key), "{key}");
        assert!(rect_of(&rig.rt, key).is_some(), "{key}");
    }
    let (line, send) = (
        rect_of(&rig.rt, notes_line::LINE).unwrap(),
        rect_of(&rig.rt, &field).unwrap(),
    );
    assert!(line[1] > send[1] + send[3], "the line stands under the box");
}

#[test]
fn a_form_takes_the_notes_along() {
    let mut rig = Rig::new(
        AskScene::Form,
        [&["One.", "Two."], &[]],
        vec![taken()],
        vec![],
    );
    crate::screen_tests::read_form(&mut rig.rt);
    write(&mut rig.rt, "form/retry_window", "45");
    assert!(rig.says("Send answers with 2 notes"));
    assert!(rig.says(TWO_GO));
    physical_chord(&mut rig.rt);
    settle(&mut rig.rt, 2);
    assert_eq!(rig.order(), "a!");
    assert_eq!(rig.answer().unwrap()["answers"]["retry_window"], 45);
}

/// A press the gate refuses commits, holds and sends nothing.
#[test]
fn a_press_the_gate_refuses_leaves_the_notes_as_they_were() {
    let mut rig = Rig::plain(vec![], vec![]);
    rig.rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::just_activated(crate::gate::now(s));
    });
    let rect = rect_of(&rig.rt, &format!("{OWN_WORDS}-send")).unwrap();
    click(&mut rig.rt, rect);
    settle(&mut rig.rt, 2);
    assert_eq!(rig.order(), "");
    assert!(!rig.notes(0).unwrap().in_flight("d1"));
    assert!(!documents::sending(&rig.rt.state, &key(&rig.id, 0)));
    assert!(rig.says(TWO_GO));
}

const NEWER: &str = "art_first_newer";
const ONE_EARLIER: &str = "1 note is on an earlier version";
const ONE_LEFT_BEHIND: &str =
    "1 note is on an earlier version of a document. Your answer goes without these notes.";
const EARLIER: &str = "attachment-0-notes-earlier";

/// Replaces the question's first document with a newer copy of it.
fn replaced(attachments: &mut [Attachment]) {
    let Attached::File {
        artifact, earlier, ..
    } = &mut attachments[0].what
    else {
        panic!("a file")
    };
    earlier.push(FileVersion {
        artifact: std::mem::replace(artifact, NEWER.into()),
        byte_count: 637,
        sha256: None,
        attached_at_ms: None,
    });
}

/// The answer goes alone, and the note on the replaced copy stays the
/// person's, who can still open that copy by its words.
#[test]
fn a_note_on_a_replaced_copy_is_named_on_the_row_and_stays_there() {
    let mut rig = Rig::new(AskScene::Plain, [&["One."], &[]], vec![], vec![]);
    rig.revise(|attachments| replaced(attachments));
    assert!(rig.says(ONE_EARLIER));
    assert!(rect_of(&rig.rt, "attachment-0-notes").is_none());
    assert!(rect_of(&rig.rt, notes_line::LINE).is_none());
    assert!(rect_of(&rig.rt, notes_line::BEHIND).is_none());
    assert!(rig.named(&format!(
        "Show the earlier version of art_first.md \u{b7} {ONE_EARLIER}"
    )));

    rig.press(EARLIER);
    assert_eq!(
        rig.reading(),
        Some(FILES[0]),
        "the copy that holds the note"
    );
    // The open file stands in the place of the row that said it.
    assert!(rect_of(&rig.rt, EARLIER).is_none());
    assert!(rig.says(ONE_LEFT_BEHIND));
    rig.close();
    rig.open();
    // The rest of the row opens the file the question carries now.
    let [x, y, ..] = rect_of(&rig.rt, "attachment-0").unwrap();
    rig.rt.frame(1.);
    click(&mut rig.rt, [x, y, 40., 16.]);
    settle(&mut rig.rt, 3);
    assert_eq!(rig.reading(), Some(NEWER));
    rig.close();
    rig.open();
    rig.rt.update(|_, tx| tx.focus(EARLIER, false));
    settle(&mut rig.rt, 2);
    physical(&mut rig.rt, Key::Enter);
    settle(&mut rig.rt, 2);
    assert_eq!(rig.reading(), Some(FILES[0]), "a key opens it, too");

    rig.close();
    rig.open();
    write(&mut rig.rt, ANSWER, "Yes, print it.");
    assert!(rig.named("Send answer"));
    rig.send();
    assert_eq!(rig.order(), "!");
    let operation = rig.rt.state.panes.ask_dialog.last_answer_operation.clone();
    assert_eq!(
        operation.unwrap(),
        answer::answering(&rig.id, "Yes, print it.")
    );
    assert_eq!(rig.notes(0).unwrap().drafts[0].text, "One.");
}

/// The file is replaced while the person reads it and has a note on it: the
/// line that said the note goes gives way to one that says it doesn't.
#[test]
fn a_file_replaced_while_it_is_open_says_that_its_note_stays_behind() {
    let mut rig = Rig::new(AskScene::Plain, [&["One."], &[]], vec![], vec![]);
    let [x, y, ..] = rect_of(&rig.rt, "attachment-0").unwrap();
    click(&mut rig.rt, [x, y, 40., 16.]);
    settle(&mut rig.rt, 3);
    assert_eq!(rig.reading(), Some(FILES[0]));
    assert!(rig.says("1 note goes with your answer"));
    rig.revise_open(|attachments| replaced(attachments));
    assert_eq!(rig.reading(), Some(FILES[0]), "it stays open");
    assert!(!rig.says("1 note goes with your answer"));
    assert!(rig.says(ONE_LEFT_BEHIND));
}

#[test]
fn a_note_on_a_document_taken_out_is_named_under_the_answer() {
    let mut rig = Rig::new(AskScene::Plain, [&["One."], &[]], vec![], vec![]);
    rig.revise(|attachments| {
        attachments.remove(0);
    });
    assert!(rig.says(ONE_LEFT_BEHIND));
    assert!(rect_of(&rig.rt, EARLIER).is_none());
    let (line, send) = (
        rect_of(&rig.rt, notes_line::BEHIND).unwrap(),
        rect_of(&rig.rt, &format!("{OWN_WORDS}-send")).unwrap(),
    );
    assert!(line[1] > send[1] + send[3], "it stands under the box");
    write(&mut rig.rt, ANSWER, "Yes, print it.");
    assert!(rig.named("Send answer"));
    rig.send();
    assert_eq!(rig.order(), "!");
    assert_eq!(rig.notes(0).unwrap().drafts[0].text, "One.");
}

/// One note on a replaced copy, one on a document that was taken out, and
/// one on the newer copy: each is said where it belongs, and only the last
/// goes with the answer.
#[test]
fn notes_left_behind_on_both_stay_while_a_newer_one_goes() {
    let mut rig = Rig::new(
        AskScene::Plain,
        [&["One."], &["Two."]],
        vec![taken()],
        vec![],
    );
    let newer = Subject::Artifact {
        artifact: NEWER.into(),
        ask: rig.id.clone(),
        sha256: "b".repeat(64),
    };
    let on_newer = notes_key(&newer, None);
    let kept = on_newer.clone();
    rig.revise(|attachments| {
        replaced(attachments);
        attachments.remove(1);
    });
    assert!(rig.says(ONE_EARLIER) && rig.says(ONE_LEFT_BEHIND));
    rig.rt.update(move |s, _| {
        assert!(documents::change_drafts(s, FIRST, &kept, &newer, |notes| {
            let id = notes.add(Kind::Comment, None);
            notes.edit(&id, Some("Three.".into()), None)
        }));
    });
    settle(&mut rig.rt, 2);
    assert!(rig.says("1 note goes with your answer"));
    assert!(rig.says(ONE_EARLIER) && rig.says(ONE_LEFT_BEHIND));
    let (line, taken_out) = (
        rect_of(&rig.rt, notes_line::LINE).unwrap(),
        rect_of(&rig.rt, notes_line::BEHIND).unwrap(),
    );
    assert!(line[1] + line[3] <= taken_out[1]);
    write(&mut rig.rt, ANSWER, "Yes, print it.");
    assert!(rig.named("Send answer with 1 note"));
    rig.send();
    assert_eq!(rig.rounds().len(), 1);
    assert_eq!(rig.rounds()[0].0, ["Three."]);
    assert!(rig.answer().is_some());
    assert!(rig.rt.state.drafts.notes(&on_newer).is_none());
    assert_eq!(rig.notes(0).unwrap().drafts[0].text, "One.");
    assert_eq!(rig.notes(1).unwrap().drafts[0].text, "Two.");
}

/// The words open the copy with the notes on it, beside its text.
#[test]
fn the_earlier_copy_opens_with_its_notes() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| {
        let (_, draw) = notes_with_answer_scenes::SCENES
            .iter()
            .find(|(name, _)| *name == "ask-notes-replaced")
            .unwrap();
        draw(s);
    });
    settle(&mut rt, 4);
    let words = rect_of(&rt, EARLIER).unwrap();
    click(&mut rt, words);
    settle(&mut rt, 6);
    assert!(rect_of(&rt, "note-d:d1").is_some() && rect_of(&rt, "note-d:d2").is_some());
}
