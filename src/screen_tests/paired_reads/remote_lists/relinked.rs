//! A question open in the dialog while the link to the computer that asked
//! it is lost and found again. What the person sees and wrote stays, the
//! answer goes out over the new link only once its own list shows the same
//! question, and nothing pressed before counts.

use alfonso_core::gate::Gate;
use alfonso_core::wire::conn::{PairedError, PairedFailure};
use rune::{Key, KeyEvent, Mods};

use super::*;
use crate::dialog::one_holder::By;
use crate::panes::ask_dialog;
use crate::screen_tests::{click, keyboard_at, physical_return, queue_physical_key, rect_of};

const ID: &str = "ask-resolve";
const WORDS: &str = "Yes, one more review.";
const FIELD: &str = "ask-own-words";
const SEND: &str = "ask-own-words-send";
const ANSWER: &str = "ask.persist_answer";
const FROZEN: &[u8] = br#"{"code":"agent_move_frozen","message":"Frozen"}"#;

/// Shed's question open in the window, its answer written and not sent.
struct Written {
    w: Paired,
    workshop: Arc<Recorder>,
    shed: Arc<Recorder>,
    list: Value,
}

impl Written {
    fn new() -> Self {
        let mut list = asks_of(&focus_agent(), "");
        list["result"]
            .as_array_mut()
            .unwrap()
            .retain(|row| row["requestID"] == ID);
        // An answer names the revision it answers.
        list["result"][0]["revision"] = json!(13);
        let (mut w, workshop, shed) = two_computers(&json!({"result": []}), &list);
        w.until("Shed lists the question", |rt| {
            rt.state.model.asks.iter().any(|ask| ask.id == ID)
        });
        w.rt.update(|s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            assert!(ask_dialog::open(s, By::Itself(s.windows.first_id()), ID));
        });
        w.until("the answer's field", |rt| rect_of(rt, FIELD).is_some());
        let field = rect_of(&w.rt, FIELD).unwrap();
        click(&mut w.rt, field);
        w.rt.update(|s, _| {
            let first = s.windows.first_id();
            ask_dialog::voice_words(s, first, ID, true, |edit| edit.replace_text(WORDS));
        });
        w.idle();
        assert!(drawn(&w.rt, WORDS));
        Self {
            w,
            workshop,
            shed,
            list,
        }
    }

    /// Reaches the second paired computer, `fingerprint`, over `link`.
    fn second(&mut self, fingerprint: &str, link: Option<&Arc<Recorder>>) {
        let links = [
            (WORKSHOP.to_owned(), Some(self.workshop.link())),
            (fingerprint.to_owned(), link.map(|link| link.link())),
        ];
        self.w.rt.update(|s, _| {
            s.data
                .links
                .stand_in(&[(WORKSHOP, WORKSHOP_BOX), (fingerprint, SHED_BOX)], links);
        });
    }

    fn lose(&mut self) {
        self.second(SHED, None);
        self.w.until("Shed's link gone", |rt| {
            matches!(rt.state.data.ask_place(ID), WritePlace::Waiting(_))
        });
        self.w.idle();
    }

    /// Another recorder that lists `list`, as a new link gives it.
    fn again(list: &Value) -> Arc<Recorder> {
        let again = computer(&[]);
        takes_writes(&again);
        lists_asks(&again, list);
        again
    }

    fn find(&mut self, list: &Value) -> Arc<Recorder> {
        let again = Self::again(list);
        self.second(SHED, Some(&again));
        self.w.until("Shed's list over the new link", |_| {
            again.answered("ask.list_pending_for_user") > 0
        });
        self.w.idle();
        again
    }

    fn press_send(&mut self) {
        self.press(SEND);
    }

    fn press(&mut self, key: &str) {
        let rect = rect_of(&self.w.rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
        click(&mut self.w.rt, rect);
        self.w.idle();
    }

    /// Longer than a double click and than the gate's wait: the next press
    /// is one of its own, and one the gate may count.
    fn a_while(&mut self) {
        self.w.rt.frame(1.);
    }

    fn nothing_sent(&self) {
        for computer in [&self.shed, &self.workshop, &self.w.here] {
            assert_eq!(writes(computer), []);
        }
    }
}

#[test]
fn the_same_question_is_answered_over_the_new_link_with_what_was_written() {
    let mut open = Written::new();
    let (field, keyboard) = (rect_of(&open.w.rt, FIELD), keyboard_at(&open.w.rt));
    assert!(keyboard.is_some());
    open.lose();
    assert_eq!(rect_of(&open.w.rt, FIELD), field);
    assert_eq!(keyboard_at(&open.w.rt), keyboard);
    assert!(drawn(&open.w.rt, WORDS));
    open.press_send();
    physical_return(&mut open.w.rt);
    open.w.idle();
    open.nothing_sent();

    let list = open.list.clone();
    let again = open.find(&list);
    assert_eq!(rect_of(&open.w.rt, FIELD), field);
    assert_eq!(keyboard_at(&open.w.rt), keyboard);
    assert!(drawn(&open.w.rt, WORDS));
    assert_eq!(writes(&again), [], "nothing goes by itself");
    open.a_while();
    open.press_send();
    open.w.until("one answer over the new link", |_| {
        !writes(&again).is_empty()
    });
    open.w.idle();
    assert_eq!(writes(&again), [("ask.persist_answer".into(), ID.into())]);
    let sent = again.asked().into_iter().find(|call| call.write).unwrap();
    assert_eq!(sent.params["answer"], WORDS);
    open.nothing_sent();
}

#[test]
fn question_move_freeze_ending_within_the_deadline_takes_one_answer() {
    let mut open = Written::new();
    open.shed.replace_with_refusal(ANSWER, json!({}), FROZEN);
    open.press_send();
    open.w.until("the first call to the frozen computer", |_| {
        writes(&open.shed).len() == 1
    });
    open.shed
        .replace_reply_when(ANSWER, json!({}), br#"{"result":{"ok":true}}"#);
    open.w
        .until("the accepted answer and the closed dialog", |rt| {
            writes(&open.shed).len() == 2 && rect_of(rt, FIELD).is_none()
        });
    let asks: Vec<_> = open
        .shed
        .asked()
        .into_iter()
        .filter(|call| call.write)
        .collect();
    assert_eq!(
        asks[0].params, asks[1].params,
        "the resend must be the same answer and revision"
    );
    assert_eq!(asks[0].params["answer"], WORDS);
    assert_eq!(writes(&open.workshop), []);
}

#[test]
fn question_move_freeze_outlasting_the_deadline_keeps_the_answer() {
    let mut open = Written::new();
    open.w.rt.update(|s, _| {
        s.live
            .as_ref()
            .unwrap()
            .ask_deadline_for_test(std::time::Duration::from_secs(1));
    });
    open.shed.replace_with_refusal(ANSWER, json!({}), FROZEN);
    open.press_send();
    let name = &open.w.rt.state.model.agent(&open.w.agent).unwrap().name;
    let words = format!("{name} is moving to another computer. Try again in a moment.");
    open.w
        .until("the move refusal and the answer still on screen", |rt| {
            drawn(rt, &words) && drawn(rt, WORDS)
        });
    assert_eq!(writes(&open.shed), [(ANSWER.into(), ID.into())]);
    assert!(rect_of(&open.w.rt, FIELD).is_some());
}

/// A former holder still lists a question it no longer has. The holder
/// lookup is answered independently of the listings of both computers.
fn missing_after_move(found: bool) -> Written {
    let mut open = Written::new();
    let agent = open.w.agent.clone();
    open.w.hold_elsewhere(
        &agent,
        &[
            (WORKSHOP, WORKSHOP_BOX, Some(&open.workshop)),
            (SHED, SHED_BOX, Some(&open.shed)),
        ],
        (SHED_BOX, "Shed"),
    );
    let (ask, mut questions) = tokio::sync::mpsc::unbounded_channel();
    open.w
        .rt
        .update(move |s, _| crate::shown::ShownBy::quiet(&mut s.data.places).connect(ask));
    open.shed.replace_reply_when(
        ANSWER,
        json!({}),
        br#"{"result":{"ok":false,"code":"not_found"}}"#,
    );
    let mut row = if found {
        open.list["result"][0].clone()
    } else {
        Value::Null
    };
    if found {
        row["askerAgentID"] = json!(agent);
    }
    open.workshop.reply_when(
        "ask.get",
        json!({"requestID": ID}),
        bytes(&json!({"result": row})),
    );
    open.press_send();
    let name = &open.w.rt.state.model.agent(&agent).unwrap().name;
    let words = if found {
        format!("{name} has moved to Workshop.")
    } else {
        "This ask is no longer open.".to_owned()
    };
    super::super::moved_reviews::answer_until(
        &mut open.w,
        &mut questions,
        Some((WORKSHOP_BOX, "Workshop")),
        "what became of the question",
        |rt| drawn(rt, &words),
    );
    assert_eq!(open.workshop.answered("ask.get"), 1);
    assert_eq!(writes(&open.shed), [(ANSWER.into(), ID.into())]);
    assert_eq!(
        writes(&open.workshop),
        [],
        "a lookup cannot resend the refused answer"
    );
    open
}

#[test]
fn question_move_missing_at_the_old_holder_is_answered_there_only_on_a_new_press() {
    let mut open = missing_after_move(true);
    assert!(drawn(&open.w.rt, WORDS));
    assert!(rect_of(&open.w.rt, FIELD).is_some());
    open.a_while();
    open.press_send();
    open.w.until("a fresh press on the new holder", |_| {
        writes(&open.workshop).len() == 1
    });
    let sent = sent_to(&open.workshop);
    assert_eq!(sent["answer"], WORDS);
    assert_eq!(sent["expectedRevision"], 13);
    assert_eq!(writes(&open.shed).len(), 1);
}

#[test]
fn question_move_missing_at_both_computers_is_gone() {
    let open = missing_after_move(false);
    let data = &open.w.rt.state.data;
    assert!(data.moved_question_gone(ID));
    assert!(!data.ask_ready(ID, &data.ask_at(ID)));
    assert!(drawn(&open.w.rt, WORDS));
}

/// `computer` takes a call of `method`, and its reply never comes back.
fn loses_the_reply(computer: &Recorder, method: &str) {
    computer.replace_answer(
        method,
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
}

/// The one write `computer` got, as it was sent.
fn sent_to(computer: &Recorder) -> Value {
    let mut sent: Vec<_> = computer.asked().into_iter().filter(|c| c.write).collect();
    assert_eq!(sent.len(), 1);
    sent.remove(0).params
}

/// The reply to an answer is lost, and then the link. Once the computer is
/// back and lists the question, both controls of the answer kept work.
#[test]
fn an_answer_whose_reply_was_lost_is_sent_again_or_edited_over_the_new_link() {
    let (retry, edit) = (
        format!("retry-{}", ask_dialog::ANSWER),
        format!("{}-edit", ask_dialog::ANSWER),
    );
    for again_as_it_was in [true, false] {
        let mut open = Written::new();
        loses_the_reply(&open.shed, "ask.persist_answer");
        open.press_send();
        open.w
            .until("the answer kept", |rt| rect_of(rt, &retry).is_some());
        let first = sent_to(&open.shed);
        open.lose();
        let list = open.list.clone();
        let again = open.find(&list);
        assert_eq!(writes(&again), [], "nothing goes by itself");
        open.a_while();
        if again_as_it_was {
            open.press(&retry);
            open.w.until("the answer over the new link", |_| {
                !writes(&again).is_empty()
            });
            assert_eq!(sent_to(&again), first, "another answer went");
        } else {
            open.press(&edit);
            assert!(rect_of(&open.w.rt, FIELD).is_some(), "no field to edit in");
            assert!(drawn(&open.w.rt, WORDS));
            assert_eq!(writes(&again), []);
        }
    }
}

/// The same for a question to the Fonso, which goes again only on a press
/// once its reply was lost.
#[test]
fn a_question_that_may_have_arrived_can_be_sent_again_over_the_new_link() {
    const ASK: &str = "ask.request_clarification";
    const AGAIN: &str = "ask-unsent-send";
    let lost = || Err(PairedError::Failed(PairedFailure::TimedOut));
    let mut open = Written::new();
    open.shed.answer_when(ASK, json!({}), lost());
    open.w.rt.update(|s, _| {
        let first = s.windows.first_id();
        ask_dialog::voice_words(s, first, ID, false, |edit| edit.replace_text("By when?"));
    });
    open.w.idle();
    open.a_while();
    open.press("ask-question-field-send");
    open.w
        .until("Send again", |rt| rect_of(rt, AGAIN).is_some());
    let first = sent_to(&open.shed);
    open.lose();
    assert!(rect_of(&open.w.rt, AGAIN).is_none(), "there is no link");
    let list = open.list.clone();
    let again = open.find(&list);
    again.answer_when(ASK, json!({}), lost());
    assert_eq!(writes(&again), [], "nothing goes by itself");
    open.a_while();
    open.press(AGAIN);
    open.w.until("the question over the new link", |_| {
        !writes(&again).is_empty()
    });
    assert_eq!(sent_to(&again), first, "another question went");
}

/// The dialog says that the question changed, as it does when it changes
/// over one link, and keeps the words.
#[test]
fn a_question_changed_meanwhile_is_a_changed_question_with_the_words_kept() {
    let mut open = Written::new();
    open.lose();
    let mut list = open.list.clone();
    const NOW: &str = "Shall the second review go to somebody else?";
    let row = &mut list["result"][0];
    assert!(row["question"].is_string(), "{row}");
    row["question"] = json!(NOW);
    row["revision"] = json!(40);
    let again = open.find(&list);
    assert!(drawn(&open.w.rt, NOW));
    assert!(drawn(&open.w.rt, WORDS));
    let status = rect_of(&open.w.rt, "ask-status");
    assert!(status.is_some(), "the dialog says that it changed");
    assert_eq!(writes(&again), []);
    open.nothing_sent();
}

/// Another computer in Shed's place, under the same name, box and place in
/// the list, isn't Shed: its question by the same id is not this one.
#[test]
fn another_computer_in_its_place_is_never_answered() {
    let mut open = Written::new();
    open.lose();
    let other = Written::again(&open.list);
    open.second("another-fingerprint", Some(&other));
    open.w.until("the other computer's list", |_| {
        other.answered("ask.list_pending_for_user") > 0
    });
    open.w.idle();
    if let Some(send) = rect_of(&open.w.rt, SEND) {
        click(&mut open.w.rt, send);
    }
    physical_return(&mut open.w.rt);
    open.w.idle();
    assert_eq!(writes(&other), []);
    open.nothing_sent();
}

/// Return goes down while there is no link and is still down, repeating,
/// when the new link has shown the question.
#[test]
fn a_return_held_through_the_drop_sends_nothing() {
    let mut open = Written::new();
    open.lose();
    let held = || KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    };
    queue_physical_key(&mut open.w.rt, held(), true, false);
    open.w.idle();
    let list = open.list.clone();
    let again = open.find(&list);
    for _ in 0..5 {
        queue_physical_key(&mut open.w.rt, held(), true, true);
        open.w.rt.frame(0.);
    }
    queue_physical_key(&mut open.w.rt, held(), false, false);
    open.w.idle();
    assert_eq!(writes(&again), []);
    open.nothing_sent();
}

/// The gate's wait starts over as the dialog moves to the new link: a press
/// right after it is refused, and one after the wait counts.
#[test]
fn the_wait_before_a_press_counts_starts_over_with_the_new_link() {
    let mut open = Written::new();
    open.w.rt.update(|s, _| {
        let (now, number) = (crate::gate::now(s), s.windows.number(crate::state::FIRST));
        let mut gate = Gate::default();
        gate.set_active(number, true, now);
        *s.windows.first_mut().gate = gate;
    });
    open.a_while();
    open.lose();
    let list = open.list.clone();
    let again = open.find(&list);
    open.press_send();
    assert_eq!(writes(&again), [], "the wait has only begun");
    open.a_while();
    open.press_send();
    open.w.until("the answer", |_| !writes(&again).is_empty());
    open.nothing_sent();
}

/// Files chosen in the system's dialog while the link went aren't attached,
/// and the question says so.
#[test]
fn files_chosen_after_the_link_went_say_why_they_were_not_attached() {
    let mut open = Written::new();
    open.press(&format!("{FIELD}-photos"));
    open.lose();
    open.w
        .rt
        .resolve_file_dialog_files(Some(vec!["holiday.png".into()]))
        .unwrap();
    open.w.until("why nothing was attached", |rt| {
        rt.elements().iter().any(|e| {
            !e.exiting
                && e.text.as_deref().is_some_and(|words| {
                    words.ends_with("can\u{2019}t be reached right now, so nothing was attached.")
                })
        })
    });
    assert!(drawn(&open.w.rt, WORDS), "what was written stays");
    open.nothing_sent();
}
