//! The first Allow on a permission filed on this computer: one press sets
//! this computer's approvals up and then answers that very review. Every
//! test reads the exact requests that left, in the service standing in for
//! this computer's own, and what the person was asked.

use alfonso_approval_key::CheckOutcome;
use alfonso_core::approval_registration::first_allow::{Switched, switch};
use alfonso_core::panes::approval_key::first_allow::{NOT_CONFIRMED, TWICE, UNFINISHED};

use super::super::super::assisted;
use super::super::super::lost::GET;
use super::super::super::signing::{Prompt, prompt};
use super::native::element;
use super::*;

mod both_keys;
mod bundle;
mod pictures;
mod service;
mod settings;
mod vault_kept;
use service::{REMOVE, Say, Service, TOLD};

const LINE: &str = "permission-first-allow";
/// The review's own Allow. Its press sets approvals up first while they
/// aren't.
const ALLOW: &str = "permission-answer-1";
/// A set-up offered as a step of its own.
const SET_UP: &str = "permission-setup-action";
const DECLINE: &str = "permission-answer-2";
const KEY_LINE: &str = "Verify it\u{2019}s you: 1 of 2, let Alfonso approve here.";
const REQUEST_LINE: &str = "Verify it\u{2019}s you: 2 of 2, this request.";
const MOMENT: &str = "One moment\u{2026}";
const NOT_SENT: &str = "The answer wasn\u{2019}t sent.";

/// A window with the review of a card of this computer's own open, while no
/// key of this desktop is registered or even made.
struct First {
    /// Gone before the window, whose signing waits for its answer.
    prompt: Prompt,
    w: Window,
    service: Service,
    serial: u64,
    _runtime: tokio::runtime::Runtime,
    _on: Switched,
}

fn first() -> First {
    first_with(|_| {})
}

fn first_with(before: impl FnOnce(&mut App)) -> First {
    first_over(input::window(), card(ID), before)
}

/// Opens the review of the card served as `record` in window `w`, before any
/// key of this desktop is made or registered.
fn first_over(mut w: Window, record: Value, before: impl FnOnce(&mut App)) -> First {
    let on = switch(true);
    let runtime = daemon_runtime();
    reset_store(&mut w, true);
    let prompt = prompt(&mut w);
    let service = Service::install(&mut w, &runtime, vec![record.clone()]);
    w.linked();
    w.rt.update(|s, _| before(s));
    let body = list_of(&record);
    let mut id = String::new();
    w.rt.update(|s, _| id = list_reply(s, None, &body));
    w.open(&id);
    w.until("Off on the local filing route", |s| {
        offer(s) == Some((GrantSetupAction::Local, HERE.into()))
    });
    settle_gate(&mut w);
    crate::screen_tests::read_card(&mut w.rt);
    w.until("the review's own Allow painted", |s| {
        input::button_key(s, Some(RowAction::SetUp)).is_some()
    });
    let _ = crate::gate::take_authorized();
    service.forget_calls();
    let serial = opened_serial(w.state());
    First {
        w,
        service,
        prompt,
        serial,
        _runtime: runtime,
        _on: on,
    }
}

impl First {
    /// The person presses the review's own Allow, some time after any press
    /// before it: at once would be the second click of a double click.
    fn press(&mut self) {
        self.w.rt.frame(1.);
        press(&mut self.w, ALLOW);
    }

    fn line(&self) -> Option<String> {
        element(&self.w, LINE).and_then(|line| line.label)
    }

    #[track_caller]
    fn says(&mut self, words: &str) {
        self.w.until(words, |s| {
            use crate::source::approval_key::grant::First;
            drawn(s).is_some_and(|drawn| match drawn.first {
                Some(First::Offered(held) | First::Over(held)) => held == words,
                Some(First::Running(step)) => step.line() == words,
                None => false,
            })
        });
        self.w.rt.frame(0.);
        assert_eq!(self.line().as_deref(), Some(words));
    }

    #[track_caller]
    fn asked_for(&mut self, op: &str, times: usize) {
        let deadline = Instant::now() + Duration::from_secs(8);
        while self.service.count(op) < times {
            assert!(Instant::now() < deadline, "{op} never left");
            self.w.rt.frame(0.);
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[track_caller]
    fn asks_the_person(&mut self) {
        let prompt = &self.prompt;
        self.w.until("the second question", |_| prompt.asked() == 1);
        self.w.rt.frame(0.);
    }

    /// Lets everything that could still come arrive.
    fn rest(&mut self) {
        for _ in 0..40 {
            self.w.rt.frame(0.);
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// The requests that left since the press, however the vault's and the
    /// list's own fell beside each other.
    #[track_caller]
    fn left(&mut self, expected: &[&str]) {
        self.rest();
        let mut calls = self.service.calls();
        let order = |calls: &[String]| {
            let at = |op: &str| calls.iter().position(|held| held == op);
            let known = [REGISTER, LOCAL, LIST, ANSWER].map(at);
            let known: Vec<_> = known.into_iter().flatten().collect();
            known.is_sorted()
        };
        assert!(order(&calls), "out of order: {calls:?}");
        calls.sort();
        let mut expected: Vec<String> = expected.iter().map(|op| (*op).to_owned()).collect();
        expected.sort();
        assert_eq!(calls, expected);
    }

    /// The key stays registered, nothing was answered, and the person was
    /// asked about the request `asked` times.
    #[track_caller]
    fn only_set_up(&mut self, asked: usize) {
        self.left(&[REGISTER, LOCAL, TOLD, LIST]);
        assert!(self.service.registered());
        assert_eq!(self.prompt.asked(), asked);
    }

    /// The review offers its ordinary answers again, with `words` above
    /// them.
    #[track_caller]
    fn over_with(&mut self, words: &str) {
        self.says(words);
        assert_eq!(opened_serial(self.w.state()), self.serial);
        self.w.until("the ordinary answers", |s| {
            drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.decline.is_some())
        });
        self.w.rt.frame(0.);
        assert!(element(&self.w, ALLOW).is_some_and(|row| !row.disabled));
    }
}

#[test]
fn one_press_sets_up_and_answers_with_two_questions() {
    let mut f = first();
    assert_eq!(f.line().as_deref(), Some(TWICE));
    let own = element(&f.w, ALLOW).expect("the review's own Allow");
    assert!(own.label.unwrap().starts_with("Allow, "));
    let offered = [ALLOW, DECLINE, LINE].map(|key| rect_of(&f.w.rt, key).unwrap());

    let registration = f.service.holds(REGISTER);
    f.press();
    f.asked_for(REGISTER, 1);
    f.says(KEY_LINE);
    let own = element(&f.w, ALLOW).expect("the pressed answer stays");
    assert!(own.disabled && own.label.unwrap().starts_with("Setting up\u{2026}, "));
    assert!(element(&f.w, DECLINE).is_some_and(|row| row.disabled));
    let drawn = |f: &First| [ALLOW, DECLINE, LINE].map(|key| rect_of(&f.w.rt, key).unwrap());
    assert_eq!(drawn(&f), offered, "nothing moves");
    assert_eq!(f.prompt.asked(), 0);

    let list = f.service.holds(LIST);
    let _ = registration.send(Say::Usual);
    f.asked_for(LIST, 1);
    f.says(MOMENT);
    let own = element(&f.w, ALLOW).expect("the pressed answer stays");
    assert!(own.disabled && own.label.unwrap().starts_with("Allow, "));
    assert_eq!(f.prompt.asked(), 0, "never signed before the fresh read");

    let answer = f.service.holds(ANSWER);
    let _ = list.send(Say::Usual);
    f.asks_the_person();
    f.says(REQUEST_LINE);
    assert_eq!(f.service.count(ANSWER), 0);

    f.prompt.answer(CheckOutcome::Approved);
    f.asked_for(ANSWER, 1);
    f.says(Status::Sending.words());
    assert_eq!(drawn(&f), offered, "nothing moves");
    let _ = answer.send(Say::Usual);
    f.w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    f.left(&[REGISTER, LOCAL, TOLD, LIST, ANSWER]);
    assert_eq!(f.prompt.asked(), 1);
    let sent = f.service.params(ANSWER);
    assert_eq!(sent[0]["choiceId"], "approve");
    assert_eq!(sent[0]["elicitationId"], ID);
    assert!(sent[0]["grantSignature"].is_object());
    let used = crate::gate::take_authorized();
    assert_eq!(used.len(), 1, "one press: {used:?}");
    assert_eq!(used[0].kind, "approval_key.first_allow");
}

#[test]
fn saying_no_to_the_first_question_registers_and_sends_nothing() {
    let mut f = first();
    f.service.says(REGISTER, Say::declined());
    f.press();
    f.says(NOT_CONFIRMED);
    f.left(&[REGISTER]);
    assert!(!f.service.registered());
    assert_eq!(f.prompt.asked(), 0);
    // The same press may follow, and asks afresh.
    f.w.until("Allow drawn again", |s| {
        input::button_key(s, Some(RowAction::SetUp)).is_some()
    });
    f.press();
    f.asks_the_person();
    f.prompt.answer(CheckOutcome::Approved);
    f.asked_for(ANSWER, 1);
}

#[test]
fn saying_no_to_the_second_question_keeps_the_key_and_sends_nothing() {
    let mut f = first();
    f.press();
    f.asks_the_person();
    f.prompt.answer(CheckOutcome::CancelledOrDeclined);
    f.over_with(NOT_CONFIRMED);
    f.only_set_up(1);
    // From here on Allow asks once, as after any set-up.
    press(&mut f.w, ALLOW);
    let prompt = &f.prompt;
    f.w.until("the ordinary question", |_| prompt.asked() == 2);
    f.prompt.answer(CheckOutcome::Approved);
    f.w.until("answered", |s| opened_serial(s) == 0);
    f.left(&[REGISTER, LOCAL, TOLD, LIST, ANSWER]);
}

#[test]
fn declining_the_review_needs_no_key() {
    let mut f = first();
    press(&mut f.w, DECLINE);
    f.w.until("declined", |s| opened_serial(s) == 0);
    f.left(&[ANSWER]);
    assert_eq!(f.service.params(ANSWER), vec![decline_params()]);
    assert_eq!(f.prompt.asked(), 0);
}

/// The list shows another request under the same id. Nothing is signed; the
/// change itself comes with the approvals watch, which closes the review.
#[test]
fn a_request_that_changed_meanwhile_is_never_signed() {
    let mut f = first();
    let vectors: Value = serde_json::from_str(include_str!(
        "../../../../../../../../fixtures/grant-card-v2.3/cases.json"
    ))
    .unwrap();
    let mut other = vectors["cases"][0]["get"]["reply"]["result"].clone();
    other["elicitationId"] = json!(ID);
    let registration = f.service.holds(REGISTER);
    f.press();
    f.asked_for(REGISTER, 1);
    f.service.list(vec![other]);
    let _ = registration.send(Say::Usual);
    f.asked_for(LIST, 1);
    f.says(NOT_SENT);
    f.only_set_up(0);
    assert!(element(&f.w, ALLOW).is_none(), "nothing left to allow here");
}

#[test]
fn a_request_that_left_the_list_or_cant_be_read_is_never_signed() {
    for gone in [true, false] {
        let mut f = first();
        if gone {
            f.service.list(vec![]);
        } else {
            f.service.says(LIST, Say::refusal("busy"));
        }
        f.press();
        f.asked_for(LIST, 1);
        f.rest();
        f.says(NOT_SENT);
        f.only_set_up(0);
    }
}

/// What the person can do to the pressed window while Connected Devices'
/// question is open. Each ends the answer; the set-up goes on to its end.
#[test]
fn leaving_the_review_during_the_first_question_ends_only_the_answer() {
    type Does = fn(&mut Window);
    let ways: [(&str, Does); 5] = [
        ("closed", |w| w.close()),
        ("covered", |w| w.cover()),
        ("moved", |w| {
            w.rt.update(|s, _| {
                let window = s.windows.first_id();
                crate::gate::placed(s, window, [0., 0., 1200., 900.]);
                crate::gate::placed(s, window, [40., 0., 1200., 900.]);
            });
        }),
        ("another window active", |w| {
            w.open_other(ID);
            w.rt.update(|s, _| {
                let other = s.windows.id_of(Some("second-review-window"));
                crate::source::approval_key::first_allow::window_activated(s, other);
            });
        }),
        ("closed and opened again", |w| {
            w.close();
            w.open(ID);
        }),
    ];
    for (way, does) in ways {
        let mut f = first();
        let registration = f.service.holds(REGISTER);
        f.press();
        f.asked_for(REGISTER, 1);
        does(&mut f.w);
        f.rest();
        let _ = registration.send(Say::Usual);
        f.asked_for(LOCAL, 1);
        f.rest();
        assert!(f.service.registered(), "{way}: the set-up ends by itself");
        assert_eq!(f.prompt.asked(), 0, "{way}: nothing is signed");
        assert_eq!(f.service.count(ANSWER), 0, "{way}");
        assert_eq!(f.service.count(REGISTER), 1, "{way}");
        if way == "closed" {
            assert_eq!(opened_serial(f.w.state()), 0, "nothing opens it again");
        }
    }
}

#[test]
fn closing_the_review_while_it_is_read_again_or_signed_sends_nothing() {
    for signing in [false, true] {
        let mut f = first();
        let list = f.service.holds(LIST);
        f.press();
        f.asked_for(LIST, 1);
        if signing {
            let _ = list.send(Say::Usual);
            f.asks_the_person();
            f.w.close();
            f.w.rt.frame(0.);
            f.prompt.answer(CheckOutcome::Approved);
        } else {
            f.w.close();
            f.w.rt.frame(0.);
            let _ = list.send(Say::Usual);
        }
        f.only_set_up(usize::from(signing));
        assert_eq!(opened_serial(f.w.state()), 0);
    }
}

/// The system's own question takes the focus. The answer waits for the
/// window to come back, and not for ever.
#[test]
fn the_answer_waits_until_the_window_is_active_again() {
    for returns in [true, false] {
        let mut f = first();
        let registration = f.service.holds(REGISTER);
        f.press();
        f.asked_for(REGISTER, 1);
        f.w.rt.update(|s, tx| crate::windows::focus(s, false, tx));
        let _ = registration.send(Say::Usual);
        f.asked_for(LIST, 1);
        f.rest();
        assert_eq!(f.prompt.asked(), 0, "not in a window that isn't active");
        f.says(MOMENT);
        if returns {
            f.w.rt.update(|s, tx| crate::windows::focus(s, true, tx));
            f.w.rt.frame(0.);
            assert_eq!(f.prompt.asked(), 0, "nor in the moment it returns");
            f.w.rt.frame(DWELL.as_secs_f64() + 0.1);
            f.asks_the_person();
            f.prompt.answer(CheckOutcome::Approved);
            f.asked_for(ANSWER, 1);
        } else {
            f.w.rt.frame(10.1);
            f.over_with(NOT_SENT);
            f.only_set_up(0);
        }
    }
}

#[test]
fn a_connection_lost_at_any_step_sends_nothing_and_registers_once() {
    for (at, op) in [REGISTER, LOCAL, TOLD, LIST].into_iter().enumerate() {
        let mut f = first();
        let _held = f.service.holds(op);
        f.press();
        f.asked_for(op, 1);
        f.service.drops(&mut f.w);
        f.rest();
        assert_eq!(f.prompt.asked(), 0, "{op}");
        assert_eq!(f.service.count(ANSWER), 0, "{op}");
        assert_eq!(f.service.count(REGISTER), 1, "{op}");
        assert_eq!(f.service.registered(), at > 0, "{op}");
        assert!(crate::gate::take_authorized().len() == 1);
    }
    // While the person is asked for the request itself.
    let mut f = first();
    f.press();
    f.asks_the_person();
    f.service.drops(&mut f.w);
    f.rest();
    f.prompt.answer(CheckOutcome::Approved);
    f.only_set_up(1);
}

/// The answer went and nothing came back: it is never sent again.
#[test]
fn an_answer_whose_reply_is_lost_goes_once() {
    let mut f = first();
    f.service.says(ANSWER, Say::Lost);
    f.press();
    f.asks_the_person();
    f.prompt.answer(CheckOutcome::Approved);
    f.asked_for(ANSWER, 1);
    f.rest();
    assert_eq!(f.service.count(ANSWER), 1);
    assert_eq!(f.prompt.asked(), 1);
}

#[test]
fn a_typed_confirmation_stands_between_the_press_and_the_answer() {
    for confirms in [true, false] {
        let mut f = first();
        f.service.says(REGISTER, Say::typed());
        f.press();
        f.w.until("Confirm painted", input::confirm_painted);
        assert!(
            f.line().is_none(),
            "Connected Devices' own words stand there"
        );
        assert_eq!(f.prompt.asked(), 0);
        let action = confirms.then_some(RowAction::Confirm);
        let key = input::button_key(f.w.state(), action).unwrap();
        press(&mut f.w, &key);
        if confirms {
            f.asks_the_person();
            f.says(REQUEST_LINE);
            f.prompt.answer(CheckOutcome::Approved);
            f.w.until("answered", |s| opened_serial(s) == 0);
            f.left(&[REGISTER, REGISTER, LOCAL, TOLD, LIST, ANSWER]);
            assert_eq!(
                f.service.params(REGISTER)[1]["confirm"],
                "review-setup-token"
            );
        } else {
            f.rest();
            f.left(&[REGISTER]);
            assert_eq!(f.prompt.asked(), 0);
            assert!(input::button_key(f.w.state(), Some(RowAction::SetUp)).is_some());
        }
    }
}

#[test]
fn a_registration_whose_reply_is_lost_is_settled_by_one_read() {
    let mut f = first();
    f.service.says(REGISTER, Say::Lost);
    f.press();
    f.asks_the_person();
    f.prompt.answer(CheckOutcome::Approved);
    f.w.until("answered", |s| opened_serial(s) == 0);
    f.left(&[REGISTER, LOCAL, TOLD, LIST, ANSWER]);

    let mut f = first();
    let lost = json!({"code": "fed_outcome_unknown", "message": "the reply was lost"});
    f.service.says(REGISTER, Say::Refusal(lost));
    f.press();
    f.asked_for(LOCAL, 1);
    f.left(&[REGISTER, LOCAL]);
    assert_eq!(f.prompt.asked(), 0);
    assert!(input::button_key(f.w.state(), Some(RowAction::SetUp)).is_some());
}

/// An answer signed with a key the vault doesn't know would lie there
/// unused, so none is made.
#[test]
fn the_vault_must_know_the_key_before_a_permission_is_answered() {
    let mut f = first();
    let refusal = json!({"error": {"code": "key_not_proven", "class": "permanent"}});
    f.service.says(TOLD, Say::Body(refusal));
    f.press();
    f.over_with(UNFINISHED);
    f.rest();
    assert_eq!((f.prompt.asked(), f.service.count(ANSWER)), (0, 0));
    assert!(f.service.registered());

    let mut f = first();
    let _held = f.service.holds(TOLD);
    f.press();
    f.asked_for(LIST, 1);
    f.rest();
    f.says(MOMENT);
    assert_eq!(f.prompt.asked(), 0, "waits for the vault");
    f.w.rt.frame(10.1);
    f.over_with(UNFINISHED);
    f.only_set_up(0);

    // An older vault without the operation checks another way.
    let mut f = first();
    f.service.says(TOLD, Say::refusal("unknown_method"));
    f.press();
    f.asks_the_person();
    f.prompt.answer(CheckOutcome::Approved);
    f.w.until("answered", |s| opened_serial(s) == 0);
    // It is told again later, in case a newer vault took its place.
    f.left(&[REGISTER, LOCAL, TOLD, TOLD, LIST, ANSWER]);
}

/// Someone who turned approvals off here is offered the set-up as a step of
/// its own, which answers nothing.
#[test]
fn after_turning_approvals_off_the_review_offers_set_up_alone() {
    let mut f = first_with(|s| {
        s.data.approval_keys.test_turned_off(true);
    });
    assert!(f.line().is_none());
    let label = element(&f.w, SET_UP).and_then(|row| row.label).unwrap();
    assert!(label.starts_with("Set up approvals"), "{label}");
    press(&mut f.w, SET_UP);
    f.w.until("the ordinary answers", allow);
    f.left(&[REGISTER, LOCAL, TOLD]);
    assert_eq!(f.prompt.asked(), 0);
    assert!(
        !f.w.state().data.approval_keys.test_is_turned_off(),
        "set up again by themselves"
    );
}

/// Turn off on this computer's own row is remembered in a file, so the next
/// Allow here doesn't undo it, and a window that only looks saves nothing.
#[test]
fn turning_approvals_off_is_remembered_until_they_are_set_up_again() {
    use alfonso_core::panes::approval_key::turned_off::{Choice, FILE};
    let folder = std::path::PathBuf::from("target/scratch")
        .join(format!("turned-off-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let saved = |turned_off| {
        let deadline = Instant::now() + Duration::from_secs(8);
        while Choice::load(&folder).unwrap() != (Choice { turned_off }) {
            assert!(Instant::now() < deadline, "never saved {turned_off}");
            thread::sleep(Duration::from_millis(2));
        }
    };
    let mut f = first_with(|s| s.data.approval_keys.load_choice(&folder));
    f.press();
    f.asks_the_person();
    f.prompt.answer(CheckOutcome::CancelledOrDeclined);
    f.over_with(NOT_CONFIRMED);
    assert!(!folder.join(FILE).exists(), "nothing was turned off");

    f.w.rt.frame(1.);
    f.w.rt.update(|s, _| {
        use crate::source::approval_key::owner::{Seat, Surface};
        let seat = Seat {
            window: s.windows.first_id(),
            surface: Surface::Row(1),
            control: "approvals-row".into(),
        };
        let rules = &s.data.approval_keys.registration;
        let off = rules.prepare_local_turn_off().expect("approvals are on");
        let press = alfonso_core::gate::Press::Direct;
        crate::source::approval_key::presses::local(s, seat, off, None, press);
    });
    f.asked_for(REMOVE, 1);
    saved(true);
    f.asked_for(LOCAL, 2);
    f.w.close();
    f.w.rt.frame(0.);
    f.w.open(ID);
    f.w.until("approvals offered as a step of their own", |s| {
        offer(s).is_some()
    });
    f.w.rt.frame(0.);
    let label = element(&f.w, SET_UP).and_then(|row| row.label).unwrap();
    assert!(label.starts_with("Set up approvals"), "{label}");
    assert!(f.w.state().data.approval_keys.test_is_turned_off());

    f.w.rt.frame(1.);
    press(&mut f.w, SET_UP);
    f.asked_for(REGISTER, 2);
    f.w.until("approvals set up again", |s| {
        !s.data.approval_keys.test_is_turned_off()
    });
    saved(false);

    f.w.rt.update(|s, _| {
        s.data.approval_keys.look_only = true;
        s.data.approval_keys.turned_off_here();
    });
    f.rest();
    saved(false);
    std::fs::remove_dir_all(&folder).unwrap();
}

/// This computer checks a screen reader's press first, so no step says
/// which of two questions is open.
#[test]
fn an_assisted_press_is_checked_first_and_its_steps_carry_no_numbers() {
    let mut f = first();
    assisted::checking(&mut f.w, None);
    f.service.forget_calls();
    assisted::assisted(&mut f.w, ALLOW);
    f.rest();
    assert_eq!(assisted::recorder(&f.w).asks.len(), 1);
    assert_eq!(
        assisted::recorder(&f.w).asks[0].summary,
        "Allow 1 permission"
    );
    f.left(&[]);
    let registration = f.service.holds(REGISTER);
    assert!(assisted::answer(&mut f.w, 0, assisted::confirmed()));
    f.asked_for(REGISTER, 1);
    f.says("Verify it\u{2019}s you: let Alfonso approve here.");
    let _ = registration.send(Say::Usual);
    f.asks_the_person();
    f.says("Verify it\u{2019}s you: this request.");
    f.prompt.answer(CheckOutcome::Approved);
    f.asked_for(ANSWER, 1);
}
