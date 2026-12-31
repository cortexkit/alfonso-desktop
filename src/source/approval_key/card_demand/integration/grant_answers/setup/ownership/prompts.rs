//! The setup prompt of a permission review around a screen reader's use of
//! it: what setup under way is called while it is spoken, and the prompt
//! coming back when the person backs out of the computer check a press on
//! Decline opened. Backing out sends nothing, so the review must still
//! offer the setup it offered before, drawn afresh from the registration as
//! it stands, while an answer that did start keeps its own note.

use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

use super::native::{element, footer_words, said};
use super::*;
use crate::source::approval_key::card_demand::integration::grant_answers::assisted;

const ACTION: &str = "permission-setup-action";
const DECLINE: &str = "permission-answer-2";
const STATUS: &str = "permission-status";

/// A review offering one kind of setup.
#[derive(Clone, Copy, Debug)]
enum Offers {
    /// First setup, for a request filed on this computer.
    Here,
    /// First setup, for a request a paired computer filed.
    Paired,
    /// Set up again, for a request a paired computer filed.
    PairedAgain,
}

impl Offers {
    const ALL: [Self; 3] = [Self::Here, Self::Paired, Self::PairedAgain];

    fn open(self, w: &mut Window, there: &Arc<Recorder>) {
        match self {
            Self::Here => local_off(w),
            Self::Paired => paired_off(w, there),
            Self::PairedAgain => {
                let key = w.approval.clone();
                rereads::paired_lost(w, there, &key);
            }
        }
    }

    fn action(self) -> RowAction {
        match self {
            Self::Here | Self::Paired => RowAction::SetUp,
            Self::PairedAgain => RowAction::SetUpAgain,
        }
    }

    /// The words painted on the control that starts setup.
    fn painted(self) -> &'static str {
        match self {
            Self::Here | Self::Paired => "Set up approvals",
            Self::PairedAgain => "Set up again",
        }
    }

    /// The first call setup makes to this computer's daemon.
    fn first_call(self) -> &'static str {
        match self {
            Self::Here => REGISTER,
            Self::Paired | Self::PairedAgain => CONFIRM,
        }
    }

    fn painted_control(self, w: &mut Window) {
        let action = Some(self.action());
        w.until("the setup control painted", |s| {
            input::button_key(s, action).is_some()
        });
    }
}

/// Opens the computer check for Decline as a screen reader does. The review
/// waits for it.
fn check_decline(w: &mut Window) {
    assisted::assisted(w, DECLINE);
    w.until("the review waits for the check", |s| {
        drawn(s).is_some_and(|d| d.status == Some(Status::Waiting))
    });
    w.rt.frame(0.);
    assert_eq!(status(w).as_deref(), Some(Status::Waiting.words()));
    assert_eq!(setup(w.state()), None);
}

fn back_out(w: &mut Window, at: usize) {
    assert!(assisted::answer(
        w,
        at,
        Outcome::Declined {
            reason: "the person said no".into(),
            retry_after_ms: None,
        }
    ));
}

#[test]
fn setup_under_way_is_spoken_as_the_action_that_was_painted() {
    for offers in Offers::ALL {
        let runtime = daemon_runtime();
        let mut w = input::window();
        let daemon = Daemon::install(&mut w, &runtime);
        let there = recorder();
        offers.open(&mut w, &there);
        offers.painted_control(&mut w);
        let action = offers.painted();
        assert!(footer_words(&w).iter().any(|words| words == action));
        assert_eq!(
            said(&w, ACTION).0,
            format!("{action}, then verify it\u{2019}s you, 1")
        );

        press_setup(&mut w, Some(offers.action()));
        w.until("setup under way", |s| setup(s) == Some(Setup::SettingUp));
        w.until("setup’s first call", |_| {
            daemon.calls().iter().any(|op| op == offers.first_call())
        });
        w.rt.frame(0.);
        assert!(
            footer_words(&w).starts_with(&["YOUR ANSWER".into(), "Setting up\u{2026}".into()]),
            "{offers:?}: {:?}",
            footer_words(&w)
        );
        assert_eq!(
            said(&w, ACTION),
            (format!("{action}, Setting up\u{2026}"), false, "button"),
            "{offers:?}"
        );
    }
}

#[test]
fn backing_out_of_an_assistive_decline_brings_the_setup_prompt_back_for_a_fresh_press() {
    for offers in Offers::ALL {
        let runtime = daemon_runtime();
        let mut w = input::window();
        let daemon = Daemon::install(&mut w, &runtime);
        let there = recorder();
        offers.open(&mut w, &there);
        assisted::checking(&mut w, None);
        settle_gate(&mut w);
        offers.painted_control(&mut w);
        let words = footer_words(&w);
        let spoken = [ACTION, DECLINE].map(|key| said(&w, key));
        assert!(words.iter().any(|line| line == offers.painted()));
        let before = drawn(w.state()).unwrap();
        let calls = daemon.calls();
        let stale = first_control(&mut w, Some(offers.action()));

        check_decline(&mut w);
        back_out(&mut w, 0);
        offers.painted_control(&mut w);
        idle(&mut w);
        assert_eq!(footer_words(&w), words, "{offers:?}: the painted prompt");
        assert_eq!(
            [ACTION, DECLINE].map(|key| said(&w, key)),
            spoken,
            "{offers:?}: the spoken prompt"
        );
        assert!(element(&w, STATUS).is_none(), "{offers:?}");
        assert_eq!(assisted::spoken(&w), ["Action cancelled."]);
        let after = drawn(w.state()).unwrap();
        assert!(after.setup_binding.is_some() && after.decline.is_some());
        assert_ne!(after.setup_binding, before.setup_binding, "{offers:?}");
        assert_ne!(after.decline, before.decline, "{offers:?}");

        // The control drawn before the check does nothing now.
        w.rt.update(|s, tx| stale.press(s, tx));
        idle(&mut w);
        assert_eq!(assisted::recorder(&w).asks.len(), 1, "{offers:?}");
        assert_eq!(daemon.calls(), calls, "{offers:?}: backing out sent");
        assert!(crate::gate::take_authorized().is_empty());

        // A fresh press asks its own check, and only then starts setup.
        assisted::assisted(&mut w, ACTION);
        assert_eq!(assisted::recorder(&w).asks.len(), 2, "{offers:?}");
        assert_eq!(daemon.calls(), calls);
        assert!(assisted::answer(&mut w, 1, assisted::confirmed()));
        w.until("the fresh press starts setup", |_| {
            daemon.calls().iter().any(|op| op == offers.first_call())
        });
        assert_eq!(crate::gate::take_authorized().len(), 1, "{offers:?}");
        assert!(answers(&there).is_empty(), "{offers:?}: nothing answered");
        assert!(!daemon.calls().contains(&ANSWER.into()), "{offers:?}");
    }
}

/// The prompt comes back only if the registration, as it stands once the
/// check ends, still calls for setup.
#[test]
fn backing_out_after_approvals_came_on_says_nothing_was_sent_beside_allow() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let _daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    Offers::PairedAgain.open(&mut w, &there);
    assisted::checking(&mut w, None);
    settle_gate(&mut w);
    check_decline(&mut w);
    there.replace_reply_when(PAIRED, json!({}), &positive(&w.approval));
    w.rt.update(|s, _| assert!(refresh(s, Some(A), true)));
    w.until("approvals are on", allow);

    back_out(&mut w, 0);
    w.until("the note that nothing was sent", |s| {
        drawn(s).is_some_and(|d| d.status == Some(Status::NotSent))
    });
    w.rt.frame(0.);
    assert_eq!(status(&w).as_deref(), Some(Status::NotSent.words()));
    assert!(allow(w.state()));
    assert_eq!(setup(w.state()), None);
    assert!(element(&w, ACTION).is_none());
}

/// An answer that started and wasn't sent keeps its note, even when the
/// person then backs out of another Decline.
#[test]
fn backing_out_keeps_the_note_of_an_answer_that_started() {
    let runtime = daemon_runtime();
    let mut w = input::window();
    let _daemon = Daemon::install(&mut w, &runtime);
    let there = recorder();
    paired_off(&mut w, &there);
    assisted::checking(&mut w, None);
    settle_gate(&mut w);
    there.answer_when(
        ANSWER,
        json!({}),
        Err(PairedError::NotSent(PairedFailure::CannotBeReached)),
    );
    let not_sent = |s: &App| drawn(s).is_some_and(|d| d.status == Some(Status::NotSent));
    check_decline(&mut w);
    assert!(assisted::answer(&mut w, 0, assisted::confirmed()));
    w.until("the answer that started wasn’t sent", |s| {
        answers(&there) == [decline_params()] && not_sent(s)
    });
    idle(&mut w);
    assert_eq!(setup(w.state()), None);

    check_decline(&mut w);
    back_out(&mut w, 1);
    w.until("the same note again", not_sent);
    idle(&mut w);
    assert_eq!(status(&w).as_deref(), Some(Status::NotSent.words()));
    assert_eq!(setup(w.state()), None);
    assert_eq!(answers(&there), [decline_params()], "nothing more was sent");
}
