//! The notes margin's Send, and its send chord, when the press may not be
//! the person's own: what asks the computer check, what passes the input
//! gate and when, what the test's wire sees go, and which changes end a
//! check still waiting. The checks asked, the presses the gate passed and
//! the rounds that went are each counted apart.

use alfonso_core::gate::Press;
use alfonso_core::wire::fleet::Owner;
use alfonso_core::wire::reviews as review;
use rune::Runtime;

use super::*;
use crate::panes::document::notes::check_support::{
    CANCELLED, SUMMARY, UNAVAILABLE, admitted, answer_check, asks, assistive, confirm_and_wait,
    confirmed, connect, declined, logical_repeat, logical_send_chord, physical_send_chord, spoken,
    summaries,
};
use crate::state::{FIRST, WindowId};

/// The note each test writes on the whole document.
const NOTE: &str = "Read this first.";
/// The chat session the sample file came from, and the Alfonso it is home
/// to, who the notes go to.
const SESSION: (&str, &str) = ("sample", "garden");
const RECIPIENT: &str = "agent_garden";
/// The document's review, in the tests whose notes were sent before.
const REVIEW: &str = "review_path";

/// The ways a press reaches the margin's Send.
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    /// A click on Send.
    Pointer,
    /// The person's own send chord, down and up with the physical Return
    /// key behind it.
    PhysicalKey,
    /// The same chord with no physical key behind it.
    LogicalKey,
    /// A screen reader's press on Send.
    Reader,
}

use How::{LogicalKey, PhysicalKey, Pointer, Reader};

impl How {
    fn direct(self) -> bool {
        matches!(self, Pointer | PhysicalKey)
    }
}

fn press(rt: &mut Runtime<App>, how: How) {
    match how {
        Pointer => hit(rt, SEND),
        PhysicalKey => physical_send_chord(rt, false),
        LogicalKey => logical_send_chord(rt),
        Reader => assistive(rt, SEND),
    }
    settle(rt, 2);
}

/// The sample file in the reader with one note written on the whole of it,
/// connected through the recorder, so a check asked here reaches no
/// computer, and the wire answering each round with the next of `replies`.
/// Returns the notes' key too.
fn ready(replies: Vec<Result<Sent, NotSent>>) -> (Runtime<App>, Calls, String) {
    let mut rt = reader(1280.);
    draft(&mut rt);
    let key = shown(&rt.state, FIRST).unwrap().0.key.clone();
    let calls = wire(&mut rt, replies, true);
    connect(&mut rt);
    settle(&mut rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (rt, calls, key)
}

/// What a press on Send passes the gate for, for the one note.
fn operation(key: &str) -> Operation {
    Operation {
        kind: "review.round",
        target: key.to_owned(),
        choice: "1 note".into(),
    }
}

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

fn open_check(rt: &mut Runtime<App>) {
    let before = asks(rt).len();
    press(rt, Reader);
    assert_eq!(asks(rt).len(), before + 1, "Send asked no check");
    assert_eq!(summaries(rt)[before], (SUMMARY.to_owned(), false));
}

fn confirm(rt: &mut Runtime<App>, calls: &Calls, at: usize) {
    let sent = calls.clone();
    confirm_and_wait(rt, at, move |_| !sent.borrow().is_empty());
}

/// Changes the first note's words to `words`, as an edit in the window `tx`
/// runs in keeps them.
fn edit_note(s: &mut App, tx: &mut Tx, key: &str, words: &str) {
    let subject = s.drafts.notes(key).unwrap().subject.clone();
    assert!(change_drafts(s, tx.window_key(), key, &subject, |notes| {
        notes.edit("d1", Some(words.into()), None)
    }));
}

/// Asserts that nothing was put to the gate, passed it or went since the
/// last look, and that the note waits as written: not frozen for a send,
/// with no round prepared, no review looked up and no send on its way.
fn assert_nothing_went(rt: &mut Runtime<App>, calls: &Calls, key: &str, case: &str) {
    assert_eq!(crate::gate::take_attempted(), [], "{case}");
    assert_eq!(crate::gate::take_authorized(), [], "{case}");
    assert_eq!(admitted(rt), [], "{case}");
    assert!(calls.borrow().is_empty(), "{case}: a round went");
    assert!(!sending(&rt.state, key), "{case}: a send is on its way");
    assert!(
        rt.state.documents.notes.held_lookup.is_none(),
        "{case}: a review was looked up"
    );
    let waiting = rt.state.drafts.notes(key).expect("the note waits");
    assert_eq!(waiting.drafts[0].text, NOTE, "{case}");
    assert!(waiting.round.is_none(), "{case}: a round was prepared");
    assert!(!waiting.in_flight("d1"), "{case}: the note was frozen");
}

/// Asserts that the round passed the gate once as a `press` and went once,
/// opening the document's review with the note as written, and that it
/// never went again.
fn assert_went(rt: &mut Runtime<App>, calls: &Calls, key: &str, press: Press, case: &str) {
    assert_eq!(crate::gate::take_authorized(), [operation(key)], "{case}");
    assert_eq!(admitted(rt), [press], "{case}");
    {
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1, "{case}");
        let Call(authorized, op, _) = &calls[0];
        assert_eq!(*authorized, operation(key), "{case}");
        assert_eq!(*op, Op::CoreReviewCreate, "{case}");
        let notes = params(&calls[0])["notes"].clone();
        assert_eq!(notes.as_array().map(Vec::len), Some(1), "{case}");
        assert_eq!(notes[0]["text"], NOTE, "{case}");
    }
    settle(rt, 3);
    assert!(
        rt.state.drafts.notes(key).is_none(),
        "{case}: the round left the note"
    );
    settle(rt, 10);
    assert_eq!(calls.borrow().len(), 1, "{case}: sent again on its own");
}

// A click on Send and the person's own send chord send at once, through the
// gate once, asking nothing. A screen reader's press, and the chord with no
// physical key behind it, ask one computer check first: until it is
// confirmed nothing is put to the gate, frozen, looked up or sent. Once
// confirmed, the round waits out the gate's dwell in the window back in
// front, then passes the gate once as a screen reader's press and goes
// once.
#[test]
fn each_kind_of_press_on_the_margins_send_asks_once_or_sends_at_once() {
    for how in [LogicalKey, Reader, Pointer, PhysicalKey] {
        let case = format!("{how:?}");
        let (mut rt, calls, key) = ready(vec![taken()]);
        press(&mut rt, how);
        if how.direct() {
            assert_eq!(summaries(&mut rt), [], "{case} asked");
            assert_went(&mut rt, &calls, &key, Press::Direct, &case);
        } else {
            assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
            settle(&mut rt, 4);
            assert_nothing_went(&mut rt, &calls, &key, &format!("{case} before"));
            confirm(&mut rt, &calls, 0);
            assert_went(&mut rt, &calls, &key, Press::Assistive, &case);
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A held chord's repeat, physical or not, and any press in a window that
// hasn't settled or that a script drives, asks nothing and sends nothing.
#[test]
fn a_repeat_an_unsettled_or_a_scripted_window_asks_and_sends_nothing_from_the_margin() {
    for case in [
        "physical repeat",
        "logical repeat",
        "unsettled reader",
        "unsettled pointer",
        "unsettled key",
        "scripted reader",
        "scripted pointer",
        "scripted key",
    ] {
        let (mut rt, calls, key) = ready(vec![taken()]);
        rt.update(move |s, _| {
            if case.starts_with("unsettled") {
                *s.windows.first_mut().gate = Gate::default();
            } else if case.starts_with("scripted") {
                s.windows.first_mut().gate.look_only();
            }
        });
        match case {
            "physical repeat" => physical_send_chord(&mut rt, true),
            "logical repeat" => logical_repeat(&mut rt),
            _ if case.ends_with("reader") => press(&mut rt, Reader),
            _ if case.ends_with("pointer") => press(&mut rt, Pointer),
            _ => press(&mut rt, LogicalKey),
        }
        settle(&mut rt, 4);
        assert_eq!(summaries(&mut rt), [], "{case} asked");
        assert_nothing_went(&mut rt, &calls, &key, case);
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A check that is declined, whose answer is lost, that the person's own
// click on Send ends, or that a change to what was pressed ends, sends
// nothing and takes no late answer: the document closed and opened again,
// a new version of it read, the note edited and the edit undone, whom the
// file's session belongs to changing, and the document's review found.
// After any of these but the direct press, which sends once itself, a
// fresh press asks again and sends once.
#[test]
fn an_ended_margin_check_sends_nothing_and_a_fresh_press_sends_once() {
    for case in [
        "declined",
        "lost",
        "direct press",
        "closed and opened again",
        "a new version of the document",
        "the note edited and undone",
        "the recipient changed",
        "the document's review found",
    ] {
        let (mut rt, calls, key) = ready(vec![taken()]);
        open_check(&mut rt);
        let mut said = Vec::new();
        match case {
            "declined" => {
                assert!(answer_check(&mut rt, 0, declined()), "{case}");
                rt.frame(0.);
                said.push((first(&rt), CANCELLED));
            }
            "lost" => {
                asks(&mut rt)[0].lose();
                rt.frame(0.);
                said.push((first(&rt), UNAVAILABLE));
            }
            "direct press" => press(&mut rt, Pointer),
            "closed and opened again" => {
                rt.update(|s, _| s.close_dialog(s.windows.first_id()));
                settle(&mut rt, 3);
                open(&mut rt);
            }
            "a new version of the document" => {
                rt.update(|s, _| {
                    let view = shown_mut(s, FIRST).unwrap();
                    let Subject::File { sha256, .. } = &mut view.subject else {
                        panic!("the sample file's notes are on a file");
                    };
                    sha256.push('0');
                });
                settle(&mut rt, 2);
            }
            "the note edited and undone" => {
                hit(&mut rt, "edit-d:d1");
                text(&mut rt, "!");
                assert_eq!(held(&rt).drafts[0].text, format!("{NOTE}!"), "{case}");
                rt.key(KeyEvent {
                    key: Key::Command('z'),
                    mods: Mods::default(),
                });
                settle(&mut rt, 3);
                escape(&mut rt);
            }
            "the recipient changed" => {
                rt.update(|s, _| {
                    s.data.owners.apply_answer(
                        (SESSION.0.into(), SESSION.1.into()),
                        Some(Owner::Agent("agent_elsewhere".into())),
                        false,
                    );
                });
                settle(&mut rt, 2);
            }
            _ => {
                let found = key.clone();
                rt.update(move |s, _| {
                    s.documents
                        .notes
                        .activity
                        .found(&found, &Ok(Some(REVIEW.into())));
                });
                settle(&mut rt, 2);
            }
        }
        assert!(asks(&mut rt)[0].closed(), "{case}: the check still waits");
        if !matches!(case, "declined" | "lost") {
            assert!(
                !answer_check(&mut rt, 0, confirmed()),
                "{case}: the window still took the answer"
            );
        }
        settle(&mut rt, 4);
        assert_eq!(spoken(&mut rt), said, "{case}");
        if case == "direct press" {
            assert_went(&mut rt, &calls, &key, Press::Direct, case);
            continue;
        }
        assert_nothing_went(&mut rt, &calls, &key, case);
        if case == "the document's review found" {
            // The round now joins that review rather than opening one.
            continue;
        }
        open_check(&mut rt);
        confirm(&mut rt, &calls, 1);
        assert_went(&mut rt, &calls, &key, Press::Assistive, case);
    }
}

// The recipient changed and put back within one batch of arrivals ends a
// check, each change being looked at as it reaches the app's data. The
// same recipient answered again, and another document's review read, leave
// it to finish.
#[test]
fn a_recipient_changed_and_put_back_in_one_batch_ends_a_margin_check() {
    let holding = ["the same recipient again", "another document's review read"];
    for case in ["the recipient changed and put back"]
        .into_iter()
        .chain(holding)
    {
        let (mut rt, calls, key) = ready(vec![taken()]);
        open_check(&mut rt);
        rt.update(move |s, _| {
            let answer = |s: &mut App, agent: &str| {
                s.data.owners.apply_answer(
                    (SESSION.0.into(), SESSION.1.into()),
                    Some(Owner::Agent(agent.into())),
                    false,
                );
                s.screen_reader.arrived(&s.data, &s.model);
            };
            match case {
                "the recipient changed and put back" => {
                    answer(s, "agent_elsewhere");
                    answer(s, RECIPIENT);
                }
                "the same recipient again" => answer(s, RECIPIENT),
                _ => {
                    let detail = review::Detail {
                        id: "review_elsewhere".into(),
                        document: review::Document::File {
                            path: "/Work/elsewhere.md".into(),
                        },
                        subject: None,
                        rounds: Vec::new(),
                        notes: Vec::new(),
                    };
                    s.data
                        .reviews
                        .apply_read("review_elsewhere".into(), Ok((detail, Vec::new())));
                    s.screen_reader.arrived(&s.data, &s.model);
                }
            }
        });
        rt.frame(0.);
        let holds = holding.contains(&case);
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        if holds {
            confirm(&mut rt, &calls, 0);
            assert_went(&mut rt, &calls, &key, Press::Assistive, case);
        } else {
            assert!(!answer_check(&mut rt, 0, confirmed()), "{case}");
            settle(&mut rt, 4);
            assert_nothing_went(&mut rt, &calls, &key, case);
        }
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

#[test]
fn a_kept_rounds_check_ends_when_its_holder_changes() {
    use alfonso_core::wire::bindings::LinkAnswer;

    let (mut rt, calls, key) = ready(vec![
        Err(NotSent::Moved("The Fonso moved.".into())),
        taken(),
    ]);
    press(&mut rt, Pointer);
    assert_eq!(calls.borrow().len(), 1);
    let round = rt.state.drafts.notes(&key).unwrap().round.clone().unwrap();
    let agent = rt
        .state
        .data
        .notes_agent(&rt.state.drafts.notes(&key).unwrap().subject)
        .unwrap()
        .to_owned();
    assert_eq!(crate::gate::take_authorized().len(), 1);
    crate::gate::take_attempted();
    admitted(&mut rt);
    rt.frame(1.);
    open_check(&mut rt);
    rt.update(move |s, _| {
        s.data.bindings.resolve(&agent, Some("shed"), |_| {
            LinkAnswer::Ready(crate::source::reach::scene_link())
        });
        s.screen_reader.arrived(&s.data, &s.model);
    });
    rt.frame(0.);
    assert!(asks(&mut rt)[0].cancelled());
    assert!(!answer_check(&mut rt, 0, confirmed()));
    settle(&mut rt, 4);
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(calls.borrow().len(), 1, "the old check sent a second round");
    assert_eq!(
        rt.state.drafts.notes(&key).unwrap().round.as_ref(),
        Some(&round)
    );
}

/// The sample file with a note already sent in its review [`REVIEW`], and
/// a reply and Done waiting on that note in the margin, connected through
/// the recorder, with the wire answering one round.
fn ready_on_review() -> (Runtime<App>, Calls, String) {
    let mut rt = reader(1280.);
    let drafts = shown(&rt.state, FIRST).unwrap().0.key.clone();
    let found = drafts.clone();
    rt.update(move |s, _| {
        s.documents
            .notes
            .activity
            .found(&found, &Ok(Some(REVIEW.into())));
        s.data
            .reviews
            .apply_read(REVIEW.into(), Ok((sent_review(), Vec::new())));
    });
    settle(&mut rt, 5);
    let calls = wire(&mut rt, vec![taken()], true);
    connect(&mut rt);
    hit(&mut rt, "reply-path");
    text(&mut rt, "The second one.");
    key(&mut rt, Key::Enter, Mods::default());
    hit(&mut rt, "state-path");
    settle(&mut rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (rt, calls, drafts)
}

/// The document's review as read, with its one sent note.
fn sent_review() -> review::Detail {
    review::Detail {
        id: REVIEW.into(),
        document: review::Document::File { path: PATH.into() },
        subject: None,
        rounds: vec![review::Round {
            number: 1,
            version: None,
            snapshot: review::Snapshot::Unavailable("not kept".into()),
        }],
        notes: vec![review::Note {
            id: "path".into(),
            kind: "question".into(),
            round: 1,
            anchor: None,
            text: "Which marker did the survey use?".into(),
            replacement: None,
            state: "open".into(),
            reason: None,
            replies: Vec::new(),
        }],
    }
}

/// Only Add reply and Cancel are the person's own word on a reply. When its
/// field goes any other way, because they press Reply again, close the file
/// or quit, what it held waits with their other drafts. Alfonso also waits
/// for it before it opens itself again, and Cancel still drops it.
#[test]
fn a_reply_still_being_written_is_never_lost() {
    let words = |rt: &Runtime<App>, key: &str| -> Vec<String> {
        let held = rt.state.drafts.notes(key).unwrap();
        held.replies
            .iter()
            .map(|reply| reply.text.clone())
            .collect()
    };
    let unfinished = |rt: &Runtime<App>| {
        crate::unfinished::list(&rt.state).contains(&alfonso_core::app_update::Unfinished::Form)
    };
    let (mut rt, _calls, drafts) = ready_on_review();
    // `ready_on_review` leaves a mark on this note, and a marked note offers
    // no Reply.
    hit(&mut rt, "state-path");
    hit(&mut rt, "reply-path");
    assert!(!unfinished(&rt), "an empty field holds nothing");
    text(&mut rt, "Half a thou");
    assert!(unfinished(&rt));
    rt.update(|s, tx| open_reply(s, REVIEW, "path", tx));
    settle(&mut rt, 2);
    assert_eq!(words(&rt, &drafts), ["The second one.", "Half a thou"]);
    assert!(!unfinished(&rt), "it waits with the other drafts");
    text(&mut rt, "Never mind");
    hit(&mut rt, "reply-cancel");
    assert_eq!(words(&rt, &drafts).len(), 2, "Cancel drops the words");

    hit(&mut rt, "reply-path");
    text(&mut rt, "Closed on this");
    rt.update(crate::dialog::close);
    settle(&mut rt, 2);
    assert!(shown(&rt.state, FIRST).is_none());
    assert_eq!(words(&rt, &drafts)[2], "Closed on this");

    // Edit opened on a waiting reply and left as it was adds nothing; one
    // that was changed keeps the change in its place.
    open(&mut rt);
    let first = rt.state.drafts.notes(&drafts).unwrap().replies[0].clone();
    for text_now in ["The second one.", "The second marker."] {
        let (id, was) = (first.id.clone(), first.text.clone());
        rt.update(move |s, tx| {
            edit_reply(s, &id, &was, tx);
            let field = shown_mut(s, FIRST).unwrap().replying.as_mut().unwrap();
            field.text = rune::TextEdit::new(text_now);
        });
        rt.update(crate::placement::quit);
        assert_eq!(words(&rt, &drafts).len(), 3);
        assert_eq!(words(&rt, &drafts)[0], text_now);
    }
}

// In the margin as in the reader, a check on a reply and Done ends when the
// review they are on is read again without the note they are on, or when
// Done is taken back and given again; the review read again unchanged leaves
// it to finish, and the round then goes with the reply and Done as written.
#[test]
fn a_change_to_the_reviewed_note_or_its_mark_ends_a_margin_check() {
    let holding = ["the review read again unchanged"];
    for case in ["the reply's note gone", "Done taken back and given again"]
        .into_iter()
        .chain(holding)
    {
        let (mut rt, calls, key) = ready_on_review();
        open_check(&mut rt);
        match case {
            "the reply's note gone" | "the review read again unchanged" => {
                let gone = case == "the reply's note gone";
                rt.update(move |s, _| {
                    let mut detail = sent_review();
                    if gone {
                        detail.notes.clear();
                    }
                    s.data
                        .reviews
                        .apply_read(REVIEW.into(), Ok((detail, Vec::new())));
                });
                settle(&mut rt, 2);
            }
            _ => {
                hit(&mut rt, "state-path");
                assert!(held(&rt).marks.is_empty(), "{case}: Undo kept Done");
                hit(&mut rt, "state-path");
            }
        }
        rt.frame(0.);
        let holds = holding.contains(&case);
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        let waiting = held(&rt).clone();
        assert_eq!(
            (waiting.replies.len(), waiting.marks.len()),
            (1, 1),
            "{case}"
        );
        if holds {
            let sent = calls.clone();
            confirm_and_wait(&mut rt, 0, move |_| !sent.borrow().is_empty());
            let authorized = Operation {
                kind: "review.round",
                target: key.clone(),
                choice: "1 reply and 1 mark".into(),
            };
            assert_eq!(
                crate::gate::take_authorized(),
                std::slice::from_ref(&authorized),
                "{case}"
            );
            let calls = calls.borrow();
            assert_eq!(calls.len(), 1, "{case}");
            assert_eq!(calls[0].0, authorized, "{case}");
            let p = params(&calls[0]);
            assert_eq!(p["review"], REVIEW, "{case}");
            assert_eq!(
                p["replies"],
                serde_json::json!([{ "note": "path", "text": "The second one." }]),
                "{case}"
            );
            assert_eq!(
                p["states"],
                serde_json::json!([{ "note": "path", "state": "done" }]),
                "{case}"
            );
            assert_eq!(admitted(&mut rt), [Press::Assistive], "{case}");
        } else {
            assert!(!answer_check(&mut rt, 0, confirmed()), "{case}");
            settle(&mut rt, 4);
            assert!(calls.borrow().is_empty(), "{case}: a round went");
            assert_eq!(admitted(&mut rt), [], "{case}");
            assert_eq!(crate::gate::take_authorized(), [], "{case}");
            assert!(!sending(&rt.state, &key), "{case}");
            assert!(held(&rt).round.is_none(), "{case}: a round was prepared");
        }
    }
}

// A press that waits for its check freezes no note and looks up no review.
// Once it is confirmed, the note is frozen and the document's review looked
// up; a note written while the lookup is out waits for the next round, and
// the round that goes carries only the note the press saw.
#[test]
fn a_checked_send_freezes_and_looks_up_only_once_confirmed() {
    let (mut rt, calls, key) = ready(vec![taken()]);
    rt.update(|s, _| s.documents.notes.hold_lookup = true);
    press(&mut rt, LogicalKey);
    assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)]);
    settle(&mut rt, 4);
    assert_nothing_went(&mut rt, &calls, &key, "before the answer");
    assert!(
        rt.state.documents.notes.hold_lookup,
        "the unconfirmed press started the lookup"
    );
    confirm_and_wait(&mut rt, 0, |rt| {
        rt.state.documents.notes.held_lookup.is_some()
    });
    assert_eq!(crate::gate::take_authorized(), [operation(&key)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    assert!(
        calls.borrow().is_empty(),
        "the round went before its review"
    );
    assert!(sending(&rt.state, &key));
    assert!(
        held(&rt).in_flight("d1"),
        "the confirmed press froze nothing"
    );

    whole(&mut rt);
    text(&mut rt, "A note for the next round.");
    escape(&mut rt);
    review_arrives(&mut rt, &key, Ok(Some(REVIEW.into())));
    let calls = calls.borrow();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].0, operation(&key));
    assert_eq!(calls[0].1, Op::CoreReviewRound);
    let sent = params(&calls[0]);
    assert_eq!(sent["notes"].as_array().map(Vec::len), Some(1));
    assert_eq!(sent["notes"][0]["text"], NOTE);
    assert_eq!(held(&rt).drafts.len(), 1);
    assert_eq!(held(&rt).drafts[0].text, "A note for the next round.");
}

// A round whose answer was lost stays kept. Send again, by the chord with
// no physical key behind it, asks a check of its own; until it is
// confirmed the kept round is neither sent nor changed, and once it is, the
// round goes again with the very bytes and send id of the first try.
#[test]
fn a_lost_answer_in_the_margin_and_a_checked_retry_send_the_same_bytes() {
    let (mut rt, calls, key) = ready(vec![Err(NotSent::Unknown("timed out".into())), taken()]);
    open_check(&mut rt);
    confirm(&mut rt, &calls, 0);
    assert_eq!(crate::gate::take_authorized(), [operation(&key)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    settle(&mut rt, 3);
    let kept = held(&rt)
        .round
        .clone()
        .expect("an unanswered round is kept");
    assert_eq!(kept.params, params(&calls.borrow()[0]));

    press(&mut rt, LogicalKey);
    assert_eq!(summaries(&mut rt).len(), 2);
    settle(&mut rt, 4);
    assert_eq!(calls.borrow().len(), 1, "the retry went before its check");
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(held(&rt).round.as_ref(), Some(&kept));

    let sent = calls.clone();
    confirm_and_wait(&mut rt, 1, move |_| sent.borrow().len() == 2);
    assert_eq!(crate::gate::take_authorized(), [operation(&key)]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    {
        let calls = calls.borrow();
        assert_eq!(calls[0].0, calls[1].0);
        assert_eq!(calls[0].2, calls[1].2, "the retry changed the request");
        assert_eq!(params(&calls[0])["sendId"], params(&calls[1])["sendId"]);
    }
    settle(&mut rt, 3);
    assert!(rt.state.drafts.notes(&key).is_none());
}

#[test]
fn send_inside_a_question_checks_the_computer_that_listed_the_attachment() {
    use alfonso_core::wire::{asks as wire_asks, snapshot::Update};
    let mut rt = window_of((1400., 900.));
    rt.update(|s, tx| {
        let id = scenes::ask(s);
        crate::panes::ask_dialog::open(s, crate::dialog::one_holder::By::Press(tx), &id);
        crate::panes::ask_dialog::set_reading(s, Some(0), Some(tx));
        tx.focus(crate::dialog::SURFACE, false);
    });
    settle(&mut rt, 5);
    draft(&mut rt);
    let view = shown(&rt.state, FIRST).unwrap().0;
    let Subject::Artifact { ask, .. } = &view.subject else {
        panic!("expected attachment")
    };
    let key = view.key.clone();
    let id = ask.clone();
    let agent = rt
        .state
        .model
        .asks
        .iter()
        .find(|row| row.id == id)
        .unwrap()
        .agent
        .clone();
    let calls = wire(&mut rt, vec![taken()], true);
    connect(&mut rt);
    settle(&mut rt, 3);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    let button = rect_of(&rt, SEND).unwrap();
    open_check(&mut rt);
    rt.update(move |s, _| {
        let list = serde_json::json!({"result": [{"requestID":id, "question":"Plant peas?", "askedAt":10, "askerAgentID":agent, "revision":1}]});
        let (rows, skipped) = wire_asks::pending(list.to_string().as_bytes()).unwrap();
        assert!(skipped.is_empty());
        assert_eq!(rows.len(), 1);
        s.data.scene_paired("shed");
        s.data.asks.apply_there("shed", Update::All { rows, at:None });
        assert_eq!(s.data.asks.computer_of(&id), Some(Some("shed")));
        s.screen_reader.arrived(&s.data, &s.model);
        s.data.asks.apply_there("shed", Update::All { rows:vec![], at:None });
        assert_eq!(s.data.asks.computer_of(&id), None);
        s.screen_reader.arrived(&s.data, &s.model);
    });
    settle(&mut rt, 3);
    assert_eq!(rect_of(&rt, SEND), Some(button));
    assert!(
        asks(&mut rt)[0].cancelled(),
        "another computer listed the same question"
    );
    assert!(!answer_check(&mut rt, 0, confirmed()));
    assert_nothing_went(&mut rt, &calls, &key, "changed attachment computer");
    hit(&mut rt, SEND);
    assert_went(
        &mut rt,
        &calls,
        &key,
        Press::Direct,
        "fresh attachment click",
    );
    assert!(rt.state.data.ask_replies.is_empty());
}

#[test]
fn a_held_margin_send_does_not_follow_a_changed_file_recipient() {
    let (mut rt, calls, key) = ready(vec![taken()]);
    let rect = rect_of(&rt, SEND).unwrap();
    let [x, y, w, h] = rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    let recipient = |s: &mut App, agent: &str| {
        s.data.owners.apply_answer(
            (SESSION.0.into(), SESSION.1.into()),
            Some(Owner::Agent(agent.into())),
            false,
        );
        s.screen_reader.arrived(&s.data, &s.model);
    };
    rt.update(|s, _| recipient(s, "agent_elsewhere"));
    settle(&mut rt, 3);
    assert_eq!(rect_of(&rt, SEND), Some(rect));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        calls.borrow().is_empty(),
        "the old click sent after the file's session changed owner"
    );
    assert_nothing_went(&mut rt, &calls, &key, "changed recipient");
    rt.update(|s, _| recipient(s, RECIPIENT));
    settle(&mut rt, 3);
    click(&mut rt, [rect[0] + 9., rect[1], rect[2], rect[3]]);
    settle(&mut rt, 3);
    assert_went(&mut rt, &calls, &key, Press::Direct, "fresh margin press");
}

// A pointer held on Send while the note changes, in this window or in a
// second one, is released on no Send: nothing goes. A check waiting in the
// first window ends when the second window edits. A fresh click then sends
// the note as it stands.
#[test]
fn an_edit_retires_a_held_press_and_a_second_windows_edit_ends_a_check() {
    use crate::screen_tests::window_draws::{in_window, two_windows};
    for (held_press, elsewhere) in [(true, false), (true, true), (false, true)] {
        let case = format!("held press: {held_press}, second window: {elsewhere}");
        let (mut rt, b) = two_windows();
        open(&mut rt);
        draft(&mut rt);
        let key = shown(&rt.state, FIRST).unwrap().0.key.clone();
        let calls = wire(&mut rt, vec![taken()], true);
        connect(&mut rt);
        settle(&mut rt, 2);
        crate::gate::take_authorized();
        let rect = rect_of(&rt, SEND).expect("Send is drawn");
        let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
        if held_press {
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.frame(0.);
        } else {
            open_check(&mut rt);
        }
        let edited = key.clone();
        let edit = move |s: &mut App, tx: &mut Tx| edit_note(s, tx, &edited, "Read this second.");
        if elsewhere {
            in_window(&mut rt, &b, edit);
        } else {
            rt.update(edit);
        }
        settle(&mut rt, 3);
        if held_press {
            assert_eq!(rect_of(&rt, SEND), Some(rect), "{case}: Send moved");
            rt.pointer_up(x, y);
            settle(&mut rt, 2);
            assert_eq!(summaries(&mut rt), [], "{case}: asked");
        } else {
            assert!(
                asks(&mut rt)[0].cancelled(),
                "{case}: the check still waits"
            );
            assert!(!answer_check(&mut rt, 0, confirmed()), "{case}");
            settle(&mut rt, 4);
        }
        assert!(calls.borrow().is_empty(), "{case}: the old press sent");
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(held(&rt).drafts[0].text, "Read this second.", "{case}");
        click(&mut rt, [rect[0] + 9., rect[1], rect[2], rect[3]]);
        settle(&mut rt, 3);
        let calls = calls.borrow();
        assert_eq!(calls.len(), 1, "{case}");
        assert_eq!(
            params(&calls[0])["notes"][0]["text"],
            "Read this second.",
            "{case}"
        );
    }
}
