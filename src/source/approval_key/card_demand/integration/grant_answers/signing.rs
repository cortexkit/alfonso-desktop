//! Allow on a permission review: the key store's check of the person, the
//! signature it gives, and the one answer that carries it. The check in
//! these tests is held open until the test answers it, as a person would
//! take their time with the system's prompt.

use std::sync::{Mutex, mpsc};

use alfonso_approval_key::CheckOutcome;
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use subc_client_rs::{AppConfirmAction, AppConfirmTargets};

use super::*;
use crate::source::approval_key::grant;

/// The key store's check of the person, open until [`Prompt::answer`].
pub(super) struct Prompt {
    asked: Arc<Mutex<Vec<AppConfirmAction>>>,
    answer: mpsc::Sender<CheckOutcome>,
}

impl Prompt {
    pub(super) fn asked(&self) -> usize {
        self.asked.lock().unwrap().len()
    }

    /// What the person was asked to confirm, in order.
    pub(super) fn actions(&self) -> Vec<AppConfirmAction> {
        self.asked.lock().unwrap().clone()
    }

    pub(super) fn answer(&self, outcome: CheckOutcome) {
        self.answer.send(outcome).unwrap();
    }
}

/// Holds every check the key store asks for until the test answers it.
pub(super) fn prompt(w: &mut Window) -> Prompt {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (answer, answers) = mpsc::channel();
    let answers = Mutex::new(answers);
    let seen = asked.clone();
    w.rt.update(move |s, _| {
        s.data.approval_keys.store.check_in_memory = Some(Arc::new(move |action| {
            seen.lock().unwrap().push(action);
            // A test that ends without answering declines.
            answers
                .lock()
                .unwrap()
                .recv()
                .unwrap_or(CheckOutcome::CancelledOrDeclined)
        }));
    });
    Prompt { asked, answer }
}

/// The review, once registration is proven and Allow is drawn too.
pub(super) fn allow_offered() -> (Window, Arc<Recorder>) {
    let (mut w, a) = reviewing();
    w.until("Allow offered", |s| {
        drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.decline.is_some())
    });
    w.rt.frame(0.);
    let _ = crate::gate::take_authorized();
    (w, a)
}

/// What the person is asked to confirm for the sample card: its one
/// computer by name, and the review's question with its one permission.
fn confirmation() -> AppConfirmAction {
    AppConfirmAction::ApproveGrant {
        targets: AppConfirmTargets::Names(vec!["Unknown computer ‹10000000›".into()]),
        summary: "Allow this access? (1 permission)".into(),
    }
}

/// The filing computer's reply once this desktop's Allow is final there.
pub(super) fn approved_here() -> Vec<u8> {
    let mut record = card(ID);
    record["state"] = json!("answered");
    record["answeredChoiceId"] = json!("approve");
    record["answeredAtMs"] = json!(NOW);
    record["answeredDevice"] = json!(TEST_DEVICE_FINGERPRINT);
    serde_json::to_vec(&json!({
        "result": {"ok": true, "alreadyAnswered": false, "elicitation": record}
    }))
    .unwrap()
}

pub(super) fn status_is(w: &mut Window, what: Status) {
    w.until(what.words(), |s| {
        drawn(s).is_some_and(|drawn| drawn.status == Some(what))
    });
    w.rt.frame(0.);
    assert_eq!(status(w).as_deref(), Some(what.words()));
}

/// The rows offered after an attempt that sent nothing: both, each under a
/// binding the earlier rows never had.
fn fresh_rows(w: &mut Window, before: &Drawn) {
    fresh_rows_saying(w, before, Status::NotSent);
}

/// The same, with the line saying `why`.
fn fresh_rows_saying(w: &mut Window, before: &Drawn, why: Status) {
    w.until("fresh rows after the unsent answer", |s| {
        drawn(s).is_some_and(|drawn| {
            drawn.status == Some(why)
                && drawn.allow.is_some_and(|b| Some(b) != before.allow)
                && drawn.decline.is_some_and(|b| Some(b) != before.decline)
        })
    });
}

#[test]
fn allow_waits_for_the_persons_check_then_sends_one_signed_answer_to_the_filing_computer() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    press(&mut w, "permission-answer-1");
    w.until("the key store’s check", |_| prompt.asked() == 1);
    assert!(prompt.asked.lock().unwrap()[0] == confirmation());

    // While the person is asked, nothing is sent and the review offers
    // nothing, and it never says the answer is being sent.
    status_is(&mut w, Status::Waiting);
    assert!(rect_of(&w.rt, "permission-answer-1").is_none());
    assert!(rect_of(&w.rt, "permission-answer-2").is_none());
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert!(answers(&a).is_empty());
    assert_eq!(status(&w).as_deref(), Some(Status::Waiting.words()));

    prompt.answer(CheckOutcome::Approved);
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    let sent = answers(&a);
    let [answer] = &sent[..] else {
        panic!("one answer: {sent:?}")
    };
    let mut unsigned = answer.clone();
    let signature = unsigned
        .as_object_mut()
        .unwrap()
        .remove("grantSignature")
        .expect("a signed answer");
    assert_eq!(
        unsigned,
        json!({
            "elicitationId": ID,
            "choiceId": "approve",
            "clientFeatures": ["grant-card", "grant-card-groups"],
        })
    );
    assert_eq!(
        signature["signer"],
        w.approval.as_str(),
        "the registered key"
    );
    let bytes = URL_SAFE_NO_PAD
        .decode(signature["signature_b64url"].as_str().unwrap())
        .unwrap();
    assert!(!bytes.is_empty());
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert_eq!(answers(&a).len(), 1, "nothing is sent again");
    assert_eq!(prompt.asked(), 1, "the person is asked once");
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

#[test]
fn focus_moving_to_the_systems_prompt_or_another_app_and_back_keeps_the_allow() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    press(&mut w, "permission-answer-1");
    w.until("the key store’s check", |_| prompt.asked() == 1);
    // The system's prompt takes focus from this window, and gives it back.
    w.rt.update(|s, tx| crate::windows::focus(s, false, tx));
    w.rt.frame(0.);
    w.rt.update(|s, tx| crate::windows::focus(s, true, tx));
    status_is(&mut w, Status::Waiting);

    prompt.answer(CheckOutcome::Approved);
    w.until("the accepted answer closes the review", |s| {
        opened_serial(s) == 0
    });
    assert_eq!(answers(&a).len(), 1);
    assert_eq!(prompt.asked(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1, "no second press");
}

#[test]
fn another_window_becoming_active_while_signing_cancels_and_returning_sends_nothing() {
    const OTHER: &str = "window-beside";
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    let before = drawn(w.state()).unwrap();
    let mut other = 0;
    w.rt.update(|s, _| {
        s.open_test_window(OTHER);
        other = s.windows.number(Some(OTHER));
    });
    press(&mut w, "permission-answer-1");
    w.until("the key store’s check", |_| prompt.asked() == 1);
    status_is(&mut w, Status::Waiting);

    // The other window becomes active, then this one again, all while the
    // person is still being asked.
    w.rt.update(|s, _| grant::window_activated(s, other));
    w.rt.update(|s, tx| crate::windows::focus(s, true, tx));
    status_is(&mut w, Status::NotSent);
    let waiting = drawn(w.state()).unwrap();
    assert_eq!((waiting.allow, waiting.decline), (None, None));

    // The person confirms, but the signature is never sent.
    prompt.answer(CheckOutcome::Approved);
    fresh_rows(&mut w, &before);
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert!(answers(&a).is_empty());
    assert_ne!(opened_serial(w.state()), 0, "the review stays open");
    assert_eq!(prompt.asked(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press spent");
}

#[test]
fn a_cover_while_signing_discards_the_signature_even_once_it_is_back() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    a.reply_when(ANSWER, json!({}), approved_here());
    let before = drawn(w.state()).unwrap();
    press(&mut w, "permission-answer-1");
    w.until("the key store’s check", |_| prompt.asked() == 1);
    status_is(&mut w, Status::Waiting);

    // The signature comes back to the app's inbox; the cover comes before
    // the window takes it.
    let arrived = w.arrivals.load(Ordering::SeqCst);
    prompt.answer(CheckOutcome::Approved);
    let deadline = Instant::now() + Duration::from_secs(8);
    while w.arrivals.load(Ordering::SeqCst) == arrived {
        assert!(Instant::now() < deadline, "the signature never came back");
        thread::sleep(Duration::from_millis(2));
    }
    w.cover();
    w.until("the cover ends the review", |s| drawn(s).is_none());
    for _ in 0..5 {
        w.rt.frame(0.);
    }
    assert!(answers(&a).is_empty());

    w.close();
    w.until("fresh rows after the cover", |s| {
        drawn(s).is_some_and(|drawn| {
            drawn.allow.is_some_and(|b| Some(b) != before.allow)
                && drawn.decline.is_some_and(|b| Some(b) != before.decline)
        })
    });
    assert!(answers(&a).is_empty());
    assert_eq!(prompt.asked(), 1);
}

/// Another press won't help while the system can't put the question to the
/// person, so the line says what is wrong with this computer.
#[test]
fn a_check_that_cannot_be_asked_says_so_and_offers_fresh_rows() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    let before = drawn(w.state()).unwrap();
    press(&mut w, "permission-answer-1");
    w.until("the key store’s check", |_| prompt.asked() == 1);
    prompt.answer(CheckOutcome::Unavailable);
    fresh_rows_saying(&mut w, &before, Status::CantConfirm);
    w.rt.frame(0.);
    assert_eq!(
        status(&w).as_deref(),
        Some(alfonso_core::panes::approval_key::CANT_CONFIRM_NOW)
    );
    assert!(answers(&a).is_empty());
}

#[test]
fn a_declined_check_or_a_signer_that_panics_sends_nothing_and_offers_fresh_rows() {
    let (mut w, a) = allow_offered();
    let prompt = prompt(&mut w);
    let before = drawn(w.state()).unwrap();
    press(&mut w, "permission-answer-1");
    w.until("the key store’s check", |_| prompt.asked() == 1);
    status_is(&mut w, Status::Waiting);
    prompt.answer(CheckOutcome::CancelledOrDeclined);
    fresh_rows(&mut w, &before);
    w.rt.frame(0.);
    assert_eq!(status(&w).as_deref(), Some(Status::NotSent.words()));

    // A signer that never replies: its task still reports, and nothing
    // stays waiting.
    w.rt.update(|s, _| {
        s.data.approval_keys.store.check_in_memory =
            Some(Arc::new(|_| panic!("the key store failed")));
    });
    let before = drawn(w.state()).unwrap();
    // Both presses are on the same spot. Give the second one its own click
    // rather than the second half of a double click.
    w.rt.frame(1.);
    press(&mut w, "permission-answer-1");
    fresh_rows(&mut w, &before);
    for _ in 0..3 {
        w.rt.frame(0.);
    }
    assert!(answers(&a).is_empty());
    assert_eq!(
        crate::gate::take_authorized().len(),
        2,
        "each press spent once"
    );
}
