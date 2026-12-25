//! Send in the reader's bar, and its send chord, when the press may not be
//! the person's own: what asks the computer check, what passes the input
//! gate and when, what the test's wire sees go, and which changes end a
//! check still waiting. The checks asked, the presses the gate passed and
//! the rounds that went are each counted apart.

use std::time::Duration;

use alfonso_core::gate::{EXPIRY, Press};
use alfonso_core::wire::reviews::{Detail, Kind, Subject};

use super::*;
use crate::panes::document::notes::change_drafts;
use crate::panes::document::notes::check_support::{
    ALREADY_OPEN, CANCELLED, SUMMARY, UNAVAILABLE, admitted, answer_check, asks, assistive,
    confirm_and_wait, confirmed, connect, declined, logical_repeat, logical_send_chord,
    physical_send_chord, spoken, summaries,
};
use crate::state::WindowId;

/// The reply each test writes under the first note.
const WORDS: &str = "Then say why.";
/// A second review on the sample's list. A test reads the first review's
/// notes into it, which makes it another review of the same document.
const OTHER: &str = "rv_documents_diff";

/// The ways a press reaches Send.
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    /// A click on the bar's Send.
    Pointer,
    /// The person's own send chord, down and up with the physical Return
    /// key behind it.
    PhysicalKey,
    /// The same chord with no physical key behind it.
    LogicalKey,
    /// A screen reader's press on the bar's Send.
    Reader,
}

use How::{LogicalKey, PhysicalKey, Pointer, Reader};

impl How {
    /// Whether the person's own pointer or keyboard pressed: it sends at
    /// once.
    fn direct(self) -> bool {
        matches!(self, Pointer | PhysicalKey)
    }
}

/// Presses Send by `how`, and draws the frames after.
fn press(rt: &mut Runtime<App>, how: How) {
    match how {
        Pointer => control(rt, SEND),
        PhysicalKey => {
            focus(rt);
            physical_send_chord(rt, false);
        }
        LogicalKey => {
            focus(rt);
            logical_send_chord(rt);
        }
        Reader => assistive(rt, SEND),
    }
    settle(rt, 2);
}

/// The sample review in the reader with a reply and Done waiting on its
/// first note, connected through the recorder, so a check asked here
/// reaches no computer, and the wire answering each round with the next of
/// `answers`.
fn ready_with(
    answers: impl FnOnce(&Runtime<App>) -> Vec<Result<Sent, NotSent>>,
) -> (Runtime<App>, Rounds, Config) {
    let (mut rt, config) = window(1080.);
    let answers = answers(&rt);
    let rounds = answer(&mut rt, answers);
    connect(&mut rt);
    reply(&mut rt, WORDS);
    letter(&mut rt, "d");
    settle(&mut rt, 2);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (rt, rounds, config)
}

/// [`ready_with`], with the review module taking the round.
fn ready() -> (Runtime<App>, Rounds, Config) {
    ready_with(|rt| vec![taken(rt, WORDS)])
}

/// Where the review's drafts are kept: the document's notes key and the
/// document itself.
fn on(rt: &Runtime<App>) -> crate::panes::document::notes::OnReview {
    let detail = rt.state.data.reviews.by_id[REVIEW].detail.as_ref().unwrap();
    super::super::on_review(&rt.state, detail).unwrap()
}

/// What a press on Send passes the gate for. Its target is the key the drafts
/// are kept under. [`ready_with`] writes them before a paired computer lists
/// the review, and they keep that key until they are sent.
fn operation(rt: &Runtime<App>) -> Operation {
    Operation {
        kind: "review.round",
        target: alfonso_core::drafts::notes_key(&on(rt).subject, None),
        choice: "1 reply and 1 mark".into(),
    }
}

fn first(rt: &Runtime<App>) -> WindowId {
    rt.state.windows.first_id()
}

/// Asks one check by a screen reader's press on Send.
fn open_check(rt: &mut Runtime<App>) {
    let before = asks(rt).len();
    press(rt, Reader);
    assert_eq!(asks(rt).len(), before + 1, "Send asked no check");
    assert_eq!(summaries(rt)[before], (SUMMARY.to_owned(), false));
}

/// Changes the first reply's words to `words`, as an edit in the window
/// `tx` runs in keeps them.
fn edit_reply(s: &mut App, tx: &mut rune::Tx, words: &str) {
    let detail = s.data.reviews.by_id[REVIEW].detail.as_ref().unwrap();
    let on = super::super::on_review(s, detail).unwrap();
    assert!(change_drafts(
        s,
        tx.window_key(),
        &on.key,
        &on.subject,
        |notes| {
            let id = notes.replies[0].id.clone();
            notes.edit_reply(&id, words)
        }
    ));
}

/// Reads the review again, as `change` leaves the one held.
fn reread(rt: &mut Runtime<App>, change: impl FnOnce(&mut Detail) + 'static) {
    rt.update(move |s, _| {
        let mut detail = s.data.reviews.by_id[REVIEW].detail.clone().unwrap();
        change(&mut detail);
        s.data
            .reviews
            .apply_read(REVIEW.into(), Ok((detail, Vec::new())));
    });
    settle(rt, 3);
}

/// Asserts that nothing was put to the gate, passed it or went since the
/// last look, and that the reply and Done wait as written: not frozen for
/// a send, with no round prepared and none on its way.
fn assert_nothing_went(rt: &mut Runtime<App>, rounds: &Rounds, case: &str) {
    assert_eq!(crate::gate::take_attempted(), [], "{case}");
    assert_eq!(crate::gate::take_authorized(), [], "{case}");
    assert_eq!(admitted(rt), [], "{case}");
    assert!(rounds.borrow().is_empty(), "{case}: {:?}", rounds.borrow());
    assert!(
        !crate::panes::document::notes::sending(&rt.state, &on(rt).key),
        "{case}: a send is on its way"
    );
    let waiting = drafts(rt).unwrap_or_else(|| panic!("{case}: the drafts are gone"));
    assert_eq!(
        (waiting.replies.len(), waiting.marks.len()),
        (1, 1),
        "{case}"
    );
    assert!(waiting.round.is_none(), "{case}: a round was prepared");
    assert!(
        !waiting.reply_in_flight(&waiting.replies[0].id) && !waiting.mark_in_flight(REVIEW, "n1"),
        "{case}: the drafts were frozen for a send"
    );
}

/// Asserts that the round passed the gate once as a `press` and went once,
/// with the reply and Done as written, and that it never went again.
fn assert_went(rt: &mut Runtime<App>, rounds: &Rounds, press: Press, case: &str) {
    let operation = operation(rt);
    assert_eq!(
        crate::gate::take_authorized(),
        std::slice::from_ref(&operation),
        "{case}"
    );
    assert_eq!(admitted(rt), [press], "{case}");
    {
        let rounds = rounds.borrow();
        assert_eq!(rounds.len(), 1, "{case}");
        let (authorized, op, params) = &rounds[0];
        assert_eq!(*authorized, operation, "{case}");
        assert_eq!(*op, Op::CoreReviewRound, "{case}");
        assert_eq!(params["review"], REVIEW, "{case}");
        assert_eq!(
            params["replies"],
            json!([{ "note": "n1", "text": WORDS }]),
            "{case}"
        );
        assert_eq!(
            params["states"],
            json!([{ "note": "n1", "state": "done" }]),
            "{case}"
        );
    }
    settle(rt, 3);
    assert!(drafts(rt).is_none(), "{case}: the round left drafts behind");
    settle(rt, 10);
    assert_eq!(rounds.borrow().len(), 1, "{case}: sent again on its own");
}

/// Confirms check `at` and waits for the round to go.
fn confirm(rt: &mut Runtime<App>, rounds: &Rounds, at: usize) {
    let sent = rounds.clone();
    confirm_and_wait(rt, at, move |_| !sent.borrow().is_empty());
}

// A click on Send and the person's own send chord send at once, through the
// gate once, asking nothing. A screen reader's press, and the chord with no
// physical key behind it, ask one computer check first, which no answer may
// stand for later: until it is confirmed nothing is put to the gate, nothing
// is frozen or sent, and the drafts wait as written. Once confirmed, while
// the check had the keyboard, the round waits out the gate's dwell in the
// window back in front, then passes the gate once as a screen reader's
// press and goes once.
#[test]
fn each_kind_of_press_on_send_asks_once_or_sends_at_once() {
    // The presses that may not be the person's own come first: they are the
    // ones a press handler that skips the check gets wrong.
    for how in [LogicalKey, Reader, Pointer, PhysicalKey] {
        let case = format!("{how:?}");
        let (mut rt, rounds, _config) = ready();
        press(&mut rt, how);
        if how.direct() {
            assert_eq!(summaries(&mut rt), [], "{case} asked");
            assert_went(&mut rt, &rounds, Press::Direct, &case);
        } else {
            assert_eq!(summaries(&mut rt), [(SUMMARY.to_owned(), false)], "{case}");
            settle(&mut rt, 4);
            assert_nothing_went(&mut rt, &rounds, &format!("{case} before"));
            confirm(&mut rt, &rounds, 0);
            assert_went(&mut rt, &rounds, Press::Assistive, &case);
        }
        assert_eq!(
            summaries(&mut rt).len(),
            usize::from(!how.direct()),
            "{case}"
        );
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A held chord's repeat, physical or not, and any press in a window that
// hasn't settled or that a script drives, asks nothing and sends nothing.
#[test]
fn a_repeat_an_unsettled_or_a_scripted_window_asks_and_sends_nothing() {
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
        let (mut rt, rounds, _config) = ready();
        rt.update(move |s, _| {
            if case.starts_with("unsettled") {
                *s.windows.first_mut().gate = Gate::default();
            } else if case.starts_with("scripted") {
                s.windows.first_mut().gate.look_only();
            }
        });
        match case {
            "physical repeat" => {
                focus(&mut rt);
                physical_send_chord(&mut rt, true);
            }
            "logical repeat" => {
                focus(&mut rt);
                logical_repeat(&mut rt);
            }
            _ if case.ends_with("reader") => press(&mut rt, Reader),
            _ if case.ends_with("pointer") => press(&mut rt, Pointer),
            _ => press(&mut rt, LogicalKey),
        }
        settle(&mut rt, 4);
        assert_eq!(summaries(&mut rt), [], "{case} asked");
        assert_nothing_went(&mut rt, &rounds, case);
        assert_eq!(spoken(&mut rt), [], "{case}");
    }
}

// A check that is declined, whose answer is lost or comes too late to be
// used, that the person's own press on Send ends, or that a change to what
// was pressed ends, sends nothing and takes no late answer: leaving the
// page, picking another review of the same document, the review read again
// changed under its id, the note a reply is on gone, a new version of the
// document, and Done or the reply changed and put back as they were. After
// any of these but the direct press, which sends once itself, and leaving
// the review, a fresh press asks again and sends once.
#[test]
fn an_ended_check_sends_nothing_and_a_fresh_press_sends_once() {
    for case in [
        "declined",
        "lost",
        "expired",
        "direct press",
        "another page",
        "another review of the same document",
        "the review replaced under its id",
        "the reply's note gone",
        "a new version of the document",
        "Done taken back and given again",
        "the reply edited and put back",
    ] {
        let (mut rt, rounds, _config) = ready();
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
            "expired" => {
                // An answer that reached the app longer ago than the gate
                // lets a confirmation stand.
                let at = crate::gate::now(&rt.state) - EXPIRY - Duration::from_secs(1);
                assert!(asks(&mut rt)[0].answer(confirmed(), at), "{case}");
                rt.frame(0.);
                said.push((first(&rt), UNAVAILABLE));
            }
            "direct press" => press(&mut rt, Pointer),
            "another page" => {
                rt.update(|s, _| s.show_view_keyed(crate::views::SETTINGS_PLACE));
                settle(&mut rt, 3);
            }
            "another review of the same document" => {
                rt.update(|s, _| {
                    let mut copy = s.data.reviews.by_id[REVIEW].detail.clone().unwrap();
                    copy.id = OTHER.into();
                    s.data
                        .reviews
                        .apply_read(OTHER.into(), Ok((copy, Vec::new())));
                    let list = crate::panes::artifacts::place_key(s, crate::state::FIRST);
                    s.windows.first_mut().panes.artifacts.pick(&list, OTHER);
                });
                settle(&mut rt, 3);
                assert_eq!(
                    super::super::picked_review(&rt.state, crate::state::FIRST, None).as_deref(),
                    Some(OTHER),
                    "{case}: the reader shows the other review"
                );
            }
            "the review replaced under its id" => {
                reread(&mut rt, |detail| detail.notes[1].text.push_str(" Again."));
            }
            "the reply's note gone" => {
                reread(&mut rt, |detail| detail.notes.retain(|n| n.id != "n1"))
            }
            "a new version of the document" => {
                reread(&mut rt, |detail| match &mut detail.subject {
                    Some(Subject::File { sha256, .. } | Subject::Artifact { sha256, .. }) => {
                        sha256.push('0');
                    }
                    _ => panic!("the sample review names no version of its document"),
                })
            }
            "Done taken back and given again" => {
                focus(&mut rt);
                letter(&mut rt, "u");
                assert!(drafts(&rt).unwrap().marks.is_empty(), "{case}: u kept Done");
                letter(&mut rt, "d");
            }
            _ => {
                rt.update(|s, tx| edit_reply(s, tx, "Say more."));
                rt.update(|s, tx| edit_reply(s, tx, WORDS));
                settle(&mut rt, 2);
            }
        }
        assert!(asks(&mut rt)[0].closed(), "{case}: the check still waits");
        if !matches!(case, "declined" | "lost" | "expired") {
            assert!(
                !answer_check(&mut rt, 0, confirmed()),
                "{case}: the window still took the answer"
            );
        }
        settle(&mut rt, 4);
        assert_eq!(spoken(&mut rt), said, "{case}");
        if case == "direct press" {
            assert_went(&mut rt, &rounds, Press::Direct, case);
            continue;
        }
        assert_nothing_went(&mut rt, &rounds, case);
        if matches!(case, "another page" | "another review of the same document") {
            continue;
        }
        open_check(&mut rt);
        confirm(&mut rt, &rounds, 1);
        assert_went(&mut rt, &rounds, Press::Assistive, case);
    }
}

// Changes from the connection that one poll takes together, the first
// changing the review and the next putting it back, still end a check:
// each is looked at as it reaches the app's data, before the model catches
// up. The same review read again unchanged, another review read, drafts
// written on another document, the keyboard moving, and a second screen
// reader's press while the check waits (which is told one is already open)
// all leave it to finish and send once.
#[test]
fn a_change_put_back_in_one_batch_ends_a_check_and_unrelated_activity_does_not() {
    let holding = [
        "the same review read again",
        "another review read",
        "drafts on another document",
        "the keyboard moved",
        "a second screen reader press",
    ];
    for case in [
        "the review changed and put back",
        "the reply's note gone and back",
    ]
    .into_iter()
    .chain(holding)
    {
        let (mut rt, rounds, _config) = ready();
        open_check(&mut rt);
        match case {
            "drafts on another document" => rt.update(|s, tx| {
                let subject = Subject::File {
                    path: "/Work/elsewhere.md".into(),
                    sha256: "0".into(),
                    agent: "agent_elsewhere".into(),
                };
                let key = alfonso_core::drafts::notes_key(&subject, None);
                assert!(change_drafts(s, tx.window_key(), &key, &subject, |notes| {
                    notes.add(Kind::Comment, None);
                    true
                }));
            }),
            "the keyboard moved" => focus(&mut rt),
            "a second screen reader press" => press(&mut rt, Reader),
            _ => rt.update(move |s, _| {
                let original = s.data.reviews.by_id[REVIEW].detail.clone().unwrap();
                let read = |s: &mut App, id: &str, detail: Detail| {
                    s.data
                        .reviews
                        .apply_read(id.into(), Ok((detail, Vec::new())));
                    s.screen_reader.arrived(&s.data, &s.model);
                };
                match case {
                    "the review changed and put back" => {
                        let mut changed = original.clone();
                        changed.notes[0].state = "done".into();
                        read(s, REVIEW, changed);
                    }
                    "the reply's note gone and back" => {
                        let mut gone = original.clone();
                        gone.notes.retain(|n| n.id != "n1");
                        read(s, REVIEW, gone);
                    }
                    "another review read" => {
                        let mut other = original;
                        other.id = OTHER.into();
                        read(s, OTHER, other);
                        return;
                    }
                    _ => {}
                }
                read(s, REVIEW, original);
            }),
        }
        rt.frame(0.);
        let holds = holding.contains(&case);
        assert_eq!(
            asks(&mut rt)[0].cancelled(),
            !holds,
            "{case}: whether the check ended"
        );
        let said = if case == "a second screen reader press" {
            vec![(first(&rt), ALREADY_OPEN)]
        } else {
            Vec::new()
        };
        assert_eq!(spoken(&mut rt), said, "{case}");
        assert_eq!(summaries(&mut rt).len(), 1, "{case}: asked again");
        if holds {
            confirm(&mut rt, &rounds, 0);
            assert_went(&mut rt, &rounds, Press::Assistive, case);
        } else {
            assert!(!answer_check(&mut rt, 0, confirmed()), "{case}");
            settle(&mut rt, 4);
            assert_nothing_went(&mut rt, &rounds, case);
        }
    }
}

/// Move only the listing. The review, subject, selected note and draft stay
/// identical. A round addressed by review id would now use the other link.
fn list_there(s: &mut App) {
    assert_eq!(s.data.artifact_computer(REVIEW), None);
    let rows = std::mem::take(&mut s.data.artifacts.by_agent);
    assert!(
        rows.values()
            .any(|list| list.rows.iter().any(|row| row.names(REVIEW)))
    );
    s.data.scene_paired("shed");
    s.data
        .remote_artifacts
        .entry("shed".into())
        .or_default()
        .by_agent = rows;
    assert_eq!(s.data.artifact_computer(REVIEW), Some("shed"));
    s.screen_reader.arrived(&s.data, &s.model);
}

fn list_here(s: &mut App) {
    let remote = s.data.remote_artifacts.remove("shed").unwrap();
    s.data.artifacts.by_agent = remote.by_agent;
    assert_eq!(s.data.artifact_computer(REVIEW), None);
    s.screen_reader.arrived(&s.data, &s.model);
}

#[test]
fn a_checked_reader_send_ends_when_the_listing_computer_changes_and_returns() {
    let (mut rt, rounds, _config) = ready();
    open_check(&mut rt);
    rt.update(|s, _| {
        list_there(s);
        list_here(s);
    });
    settle(&mut rt, 3);
    assert!(
        asks(&mut rt)[0].cancelled(),
        "the computer changed during the check"
    );
    assert!(!answer_check(&mut rt, 0, confirmed()));
    assert_nothing_went(&mut rt, &rounds, "listing changed and returned");
    open_check(&mut rt);
    confirm(&mut rt, &rounds, 1);
    assert_went(&mut rt, &rounds, Press::Assistive, "fresh check");
}

#[test]
fn a_checked_reader_send_ends_when_a_paired_link_is_replaced() {
    let (mut rt, rounds, _config) = ready();
    rt.update(|s, _| list_there(s));
    settle(&mut rt, 3);
    open_check(&mut rt);
    let old = rt.state.data.computer_bindings.get("shed").unwrap().number;
    rt.update(|s, _| {
        s.data.scene_paired("shed");
        s.screen_reader.arrived(&s.data, &s.model);
    });
    assert_ne!(
        rt.state.data.computer_bindings.get("shed").unwrap().number,
        old
    );
    assert_eq!(rt.state.data.artifact_computer(REVIEW), Some("shed"));
    settle(&mut rt, 3);
    assert!(
        asks(&mut rt)[0].cancelled(),
        "a new link took the old check"
    );
    assert!(!answer_check(&mut rt, 0, confirmed()));
    assert_nothing_went(&mut rt, &rounds, "binding replaced");
    open_check(&mut rt);
    confirm(&mut rt, &rounds, 1);
    assert_went(&mut rt, &rounds, Press::Assistive, "fresh paired check");
}

// A press held on Send while the paired computer that lists the review
// comes to be reached over a new link is released on no Send: nothing goes
// over either link. A fresh click then sends the unchanged drafts once.
#[test]
fn a_held_reader_send_does_not_follow_a_replaced_paired_link() {
    let (mut rt, rounds, _config) = ready();
    rt.update(|s, _| list_there(s));
    settle(&mut rt, 3);
    let rect = rect_of(&rt, SEND).expect("Send is drawn for the listed review");
    let [x, y, w, h] = rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    let old = rt.state.data.computer_bindings.get("shed").unwrap().number;
    rt.update(|s, _| {
        s.data.scene_paired("shed");
        s.screen_reader.arrived(&s.data, &s.model);
    });
    assert_ne!(
        rt.state.data.computer_bindings.get("shed").unwrap().number,
        old
    );
    settle(&mut rt, 3);
    assert_eq!(rect_of(&rt, SEND), Some(rect), "Send moved");
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        rounds.borrow().is_empty(),
        "the old click sent over the new link"
    );
    assert_eq!(summaries(&mut rt), [], "the old click asked");
    assert_nothing_went(&mut rt, &rounds, "link replaced");
    click(&mut rt, [rect[0] + 9., rect[1], rect[2], rect[3]]);
    settle(&mut rt, 3);
    assert_went(&mut rt, &rounds, Press::Direct, "fresh click");
}

// A round whose answer was lost stays kept, and time passing sends nothing.
// Send again, by the chord with no physical key behind it, asks a check of
// its own; until it is confirmed the kept round is neither sent nor
// changed, and once it is, the round goes again with the very bytes and
// send id of the first try.
#[test]
fn a_lost_answer_keeps_the_round_and_a_checked_retry_sends_the_same_bytes() {
    let (mut rt, rounds, _config) =
        ready_with(|rt| vec![Err(NotSent::Unknown("timed out".into())), taken(rt, WORDS)]);
    let operation = operation(&rt);
    open_check(&mut rt);
    confirm(&mut rt, &rounds, 0);
    assert_eq!(
        crate::gate::take_authorized(),
        std::slice::from_ref(&operation)
    );
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    settle(&mut rt, 3);
    let kept = drafts(&rt)
        .and_then(|notes| notes.round)
        .expect("an unanswered round is kept");
    assert_eq!(kept.params, rounds.borrow()[0].2);
    settle(&mut rt, 12);
    assert_eq!(
        rounds.borrow().len(),
        1,
        "time passing sent the round again"
    );

    press(&mut rt, LogicalKey);
    assert_eq!(
        summaries(&mut rt),
        [(SUMMARY.to_owned(), false), (SUMMARY.to_owned(), false)]
    );
    settle(&mut rt, 4);
    assert_eq!(rounds.borrow().len(), 1, "the retry went before its check");
    assert_eq!(admitted(&mut rt), []);
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(drafts(&rt).and_then(|notes| notes.round), Some(kept));

    let sent = rounds.clone();
    confirm_and_wait(&mut rt, 1, move |_| sent.borrow().len() == 2);
    assert_eq!(crate::gate::take_authorized(), [operation]);
    assert_eq!(admitted(&mut rt), [Press::Assistive]);
    {
        let rounds = rounds.borrow();
        assert_eq!(rounds[0], rounds[1], "the retry was not the round kept");
        assert_eq!(rounds[1].2["sendId"], rounds[0].2["sendId"]);
    }
    settle(&mut rt, 3);
    assert!(drafts(&rt).is_none(), "the retry's answer took the drafts");
}

#[test]
fn a_held_reader_send_does_not_follow_a_changed_reply_target() {
    let (mut rt, rounds, _config) = ready();
    let rect = rect_of(&rt, SEND).unwrap();
    let [x, y, w, h] = rect;
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.frame(0.);
    reread(&mut rt, |detail| {
        assert_eq!(detail.notes[0].id, "n1");
        detail.notes[0].state = "done".into();
    });
    assert_eq!(note(&rt).state, "done");
    assert_eq!(rect_of(&rt, SEND), Some(rect));
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(
        rounds.borrow().is_empty(),
        "the old click sent after the reviewed note changed"
    );
    assert_nothing_went(&mut rt, &rounds, "changed note");
    reread(&mut rt, |detail| detail.notes[0].state = "open".into());
    click(&mut rt, [rect[0] + 9., rect[1], rect[2], rect[3]]);
    settle(&mut rt, 3);
    assert_went(&mut rt, &rounds, Press::Direct, "fresh reader press");
}

// An edit made in a second window ends a check waiting in the first, and
// retires a press held on Send in the first: the release sends nothing. A
// fresh click then sends the words as the second window left them.
#[test]
fn a_second_windows_edit_ends_a_check_and_retires_a_held_press() {
    use crate::screen_tests::window_draws::{in_window, two_windows};
    for held in [false, true] {
        let case = if held { "held press" } else { "check" };
        let (mut rt, b) = two_windows();
        rt.update(|s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            crate::reader_scene(s, REVIEW);
        });
        settle(&mut rt, 3);
        focus(&mut rt);
        let answered = taken(&rt, WORDS);
        let rounds = answer(&mut rt, vec![answered]);
        connect(&mut rt);
        reply(&mut rt, WORDS);
        letter(&mut rt, "d");
        settle(&mut rt, 3);
        crate::gate::take_authorized();
        let rect = rect_of(&rt, SEND).expect("Send is drawn");
        let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
        if held {
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            rt.frame(0.);
        } else {
            open_check(&mut rt);
        }
        in_window(&mut rt, &b, |s, tx| edit_reply(s, tx, "Friday."));
        settle(&mut rt, 3);
        if held {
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
        assert!(
            rounds.borrow().is_empty(),
            "{case}: the first window sent the second window's words"
        );
        assert_eq!(admitted(&mut rt), [], "{case}");
        assert_eq!(crate::gate::take_authorized(), [], "{case}");
        assert_eq!(drafts(&rt).unwrap().replies[0].text, "Friday.", "{case}");
        click(&mut rt, [rect[0] + 9., rect[1], rect[2], rect[3]]);
        settle(&mut rt, 2);
        assert_eq!(rounds.borrow().len(), 1, "{case}");
        assert_eq!(
            rounds.borrow()[0].2["replies"][0]["text"],
            "Friday.",
            "{case}"
        );
    }
}
