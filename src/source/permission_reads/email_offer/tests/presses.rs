//! A press's own read of the senders, driven as the save will drive it: a
//! press the window's gate authorized, without using it, starts the read,
//! and only a read that leaves the reviewed rule exactly as drawn hands it
//! on, once. Nothing here uses the authorization or sends a rule, so each
//! test also checks that neither happened.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::wire::connections::email_senders::{self, OverviewRead, OverviewTag};
use alfonso_core::wire::permissions::EmailAccount;

use super::super::press::Why;
use super::super::{Event, read_landed, watch_event};
use super::*;
use crate::source::permission_reads::PermissionsAt;

/// The control the save will press, as the gate names it.
const ALLOW: &str = "email-rule-allow";

/// What a press on Allow sending in `form` authorizes.
fn operation(form: &Form) -> Operation {
    form.review("")
        .expect("a review")
        .rule()
        .expect("a rule")
        .operation()
}

impl Rig {
    /// A press on Allow sending in the settled window, over `form`: the gate
    /// authorizes the reviewed rule without using it, and the press's read
    /// starts. The read's name, if it started.
    fn press(&mut self, form: &Form) -> Option<AttemptId> {
        let opening = opening(&self.rt.state);
        self.press_in(opening, form)
    }

    /// The same, in the form open in `opening`.
    fn press_in(&mut self, opening: Opening, form: &Form) -> Option<AttemptId> {
        let started = Rc::new(Cell::new(None));
        let (form, out) = (form.clone(), started.clone());
        self.rt.update(move |s, tx| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
            assert!(s.authorizes(ALLOW, &operation(&form), tx));
            out.set(s.start_email_press_read(opening, &form, ""));
        });
        self.rt.frame(0.);
        started.get()
    }

    fn state(&self, attempt: AttemptId) -> Option<PressRead> {
        self.rt.state.data.email_press(attempt)
    }

    fn why(&self, attempt: AttemptId) -> Option<Why> {
        self.rt.state.data.email_press_why(attempt)
    }

    /// The press read `attempt`'s match, if it can be taken now.
    fn take(&mut self, attempt: AttemptId) -> Option<Matched> {
        self.rt.state.data.take_email_press_match(attempt)
    }

    /// Waits until the press read `attempt` has answered, one way or the
    /// other.
    fn answered(&mut self, attempt: AttemptId) {
        self.until("the press's read answering", move |s| {
            s.data.email_press(attempt) != Some(PressRead::Reading)
        });
    }

    /// Whether the window's gate still holds an unused authorization for
    /// `operation`: using it here, in the test, proves nothing used it.
    fn unspent(&mut self, operation: &Operation) -> bool {
        let held = Rc::new(Cell::new(false));
        let (operation, out) = (operation.clone(), held.clone());
        self.rt.update(move |s, _| {
            let window = s.windows.first_id();
            out.set(s.consumes(window, &operation));
        });
        held.get()
    }
}

/// This computer, ready, with its first frame read, and its frames.
fn ready_here() -> (Rig, UnboundedSender<Vec<u8>>) {
    let (here, frames) = computer();
    let mut rig = rig(here, &[]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(HERE);
    (rig, frames)
}

/// Nothing was written to `recorder`.
fn nothing_written(recorder: &Recorder) -> bool {
    recorder.asked().iter().all(|asked| !asked.write)
}

/// A read that gives the same senders matches. The match is handed on
/// once, with exactly the reviewed rule, for this computer and Ada, over
/// the connection the senders were read on; the press's authorization is
/// left for the save to use, and nothing is sent. A press made over exactly
/// the same choices afterwards is a press of its own.
#[test]
fn an_unchanged_press_read_matches_once_and_leaves_the_authorization_unused() {
    let (mut rig, _frames) = ready_here();
    let form = form(rig.offer(), "This computer", "fixture@example.test");
    let review = form.review("").unwrap();
    crate::gate::take_authorized();
    let attempt = rig.press(&form).expect("the press reads");
    assert_eq!(asked(&rig.here, SENDERS), 2, "one more read, for the press");
    assert_eq!(asked(&rig.here, OVERVIEW), 2);
    rig.answered(attempt);
    assert_eq!(rig.state(attempt), Some(PressRead::Matched));
    assert!(crate::gate::take_authorized().is_empty(), "nothing used it");

    let matched = rig.take(attempt).expect("the match, once");
    assert_eq!(matched.attempt(), attempt);
    assert_eq!(matched.opening(), opening(&rig.rt.state));
    assert_eq!(matched.review(), &review);
    assert_eq!(matched.rule(), &review.rule().unwrap());
    assert_eq!(matched.at(), PermissionsAt::Here);
    assert_eq!(matched.agent(), ADA);
    assert!(matched.local_link().is_some());
    assert!(matched.paired_route().is_none());
    assert!(matched.stands(&rig.rt.state.data));
    assert!(rig.take(attempt).is_none());
    assert_eq!(rig.state(attempt), None);

    let again = rig.press(&form).expect("a new press reads again");
    assert_ne!(again, attempt, "every press has a read of its own");
    rig.answered(again);
    assert_eq!(rig.state(again), Some(PressRead::Matched));
    assert!(
        rig.unspent(&operation(&form)),
        "the authorization is unused"
    );
    assert!(nothing_written(&rig.here));
}

/// A paired computer's press reads its senders over its own link, and the
/// match names that computer and the link.
#[test]
fn a_paired_press_read_matches_over_the_computers_own_link() {
    let (here, _frames) = computer();
    let (workshop, frames) = workshop();
    let mut rig = rig(here, &[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.choose(WORKSHOP_BOX);
    let watching = workshop.clone();
    rig.until("the workshop's watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(WORKSHOP_BOX);
    let form = form(rig.offer(), "Workshop", "fixture@example.test");
    let attempt = rig.press(&form).expect("the press reads");
    rig.answered(attempt);
    assert_eq!(asked(&workshop, SENDERS), 2);
    assert_eq!(asked(&rig.here, SENDERS), 0);
    let matched = rig.take(attempt).unwrap();
    assert_eq!(matched.at(), PermissionsAt::Paired(WORKSHOP_BOX.into()));
    assert_eq!(matched.rule().computer(), WORKSHOP_BOX);
    assert!(matched.paired_route().is_some());
    assert!(matched.local_link().is_none());
    assert!(matched.stands(&rig.rt.state.data));
    assert!(nothing_written(&workshop));
}

/// No read starts for a press the offer can't take: before the senders
/// can be relied on, over a form drawn before the offer changed, or while
/// the form's previous press is still reading.
#[test]
fn a_press_the_offer_cant_take_reads_nothing() {
    let (here, frames) = computer();
    let mut rig = rig(here, &[]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(HERE);
    let drawn = form(rig.offer(), "This computer", "fixture@example.test");

    // The overview names the connection anew: the form drawn before shows
    // nothing different, but it wasn't drawn over what is offered now.
    rig.here.replace_reply_when(
        OVERVIEW,
        json!({}),
        &overview(&[("gmail-work", "oauth:google-workspace", "Renamed")]),
    );
    frames.send(frame("second")).unwrap();
    rig.until("the new name", |s| {
        senders_in(s, HERE).is_some_and(|senders| {
            senders
                .list()
                .is_some_and(|list| list[0].name.as_deref() == Some("Renamed"))
        })
    });
    assert_eq!(rig.press(&drawn), None);
    assert_eq!(asked(&rig.here, SENDERS), 2, "no read for that press");

    let current = form(rig.offer(), "This computer", "fixture@example.test");
    let held = rig.here.pause_reply(SENDERS);
    let first = rig.press(&current).expect("the press reads");
    let live = |s: &App| s.data.email_press_live(opening(s));
    assert!(
        live(&rig.rt.state),
        "Allow sending can't be pressed meanwhile"
    );
    assert_eq!(rig.press(&current), None, "one press at a time");
    held.send(()).unwrap();
    rig.answered(first);
    assert!(live(&rig.rt.state), "nor while its match waits to be taken");
    assert!(rig.take(first).is_some());
    assert!(!live(&rig.rt.state));
    assert_eq!(asked(&rig.here, SENDERS), 3);
    assert!(nothing_written(&rig.here));
}

/// A press read that answers with senders that can't be trusted makes the
/// whole offer a failed one: From has nothing to offer and the sentence
/// goes. The senders are read once more, and no more; once that read
/// answers, a new review can be made. The press is spent for nothing.
#[test]
fn a_malformed_press_read_fails_the_offer_and_reads_once_more() {
    let (mut rig, _frames) = ready_here();
    let mut drawn = form(rig.offer(), "This computer", "fixture@example.test");
    let good = bytes(&discovery()["reply"]);
    // The press's read gets a list with an address that isn't one plain
    // mailbox beside a good one, which spoils the whole list.
    rig.here.replace_reply_when(
        SENDERS,
        json!({}),
        &senders(&[
            discovery()["reply"]["senders"][0].clone(),
            sender("gmail-other", "two words@example.test"),
        ]),
    );
    let press_read = rig.here.pause_reply(SENDERS);
    let attempt = rig.press(&drawn).expect("the press reads");
    rig.here.replace_reply_when(SENDERS, json!({}), &good);
    let fresh_read = rig.here.pause_reply(SENDERS);
    press_read.send(()).unwrap();
    rig.answered(attempt);
    assert_eq!(rig.state(attempt), Some(PressRead::Retired));
    assert_eq!(rig.why(attempt), Some(Why::ReadFailed));
    assert!(rig.take(attempt).is_none());
    assert!(rig.senders(HERE).is_invalid());
    assert!(!rig.usable(HERE));
    drawn.refresh(rig.offer());
    assert_eq!(drawn.shown(Field::From), None);
    assert!(drawn.choices(Field::From).is_empty());
    assert_eq!(drawn.summary(""), None);
    assert!(drawn.shown(Field::Computer).is_some());

    let reading = rig.here.clone();
    rig.until("one fresh read", move |_| asked(&reading, SENDERS) == 3);
    fresh_read.send(()).unwrap();
    rig.ready(HERE);
    rig.idle();
    assert_eq!(asked(&rig.here, SENDERS), 3, "one fresh read, and no more");
    drawn.refresh(rig.offer());
    assert_eq!(drawn.shown(Field::From), None, "a new review is needed");
    assert!(drawn.pick(&row(&drawn, Field::From, "fixture@example.test")));
    assert!(rig.unspent(&operation(&drawn)), "nothing used the press");
    assert!(nothing_written(&rig.here));
}

/// A press read that fails outright fails the offer the same way.
#[test]
fn a_failed_press_read_fails_the_offer() {
    let (mut rig, _frames) = ready_here();
    let drawn = form(rig.offer(), "This computer", "fixture@example.test");
    rig.here.replace_answer(
        SENDERS,
        json!({}),
        Err(PairedError::Failed(PairedFailure::CannotBeReached)),
    );
    let attempt = rig.press(&drawn).expect("the press reads");
    rig.answered(attempt);
    assert_eq!(rig.why(attempt), Some(Why::ReadFailed));
    let reading = rig.here.clone();
    rig.until("one fresh read", move |_| asked(&reading, SENDERS) == 3);
    rig.idle();
    assert_eq!(asked(&rig.here, SENDERS), 3);
    assert!(rig.senders(HERE).is_invalid(), "the fresh read failed too");
    assert!(nothing_written(&rig.here));
}

/// An overview that contradicts a sender's credential when the press reads
/// again fails the offer just as on the first read.
#[test]
fn an_overview_conflict_on_the_press_read_fails_the_offer() {
    let (mut rig, _frames) = ready_here();
    let drawn = form(rig.offer(), "This computer", "fixture@example.test");
    rig.here.replace_reply_when(
        OVERVIEW,
        json!({}),
        &overview(&[("gmail-work", "oauth:another-credential", "Work mail")]),
    );
    let attempt = rig.press(&drawn).expect("the press reads");
    rig.answered(attempt);
    assert_eq!(rig.why(attempt), Some(Why::ReadFailed));
    assert!(rig.senders(HERE).is_invalid());
    assert!(rig.take(attempt).is_none());
}

/// A press read that answers with another sender beside the reviewed one
/// ends without a match, and the form takes the new senders in as from any
/// read: From is chosen again over them.
#[test]
fn a_changed_press_read_ends_without_a_match_and_the_form_chooses_again() {
    let (mut rig, _frames) = ready_here();
    let mut drawn = form(rig.offer(), "This computer", "fixture@example.test");
    rig.here.replace_reply_when(
        SENDERS,
        json!({}),
        &senders(&[
            discovery()["reply"]["senders"][0].clone(),
            sender("gmail-home", "home@example.test"),
        ]),
    );
    let attempt = rig.press(&drawn).expect("the press reads");
    rig.answered(attempt);
    assert_eq!(rig.why(attempt), Some(Why::Changed));
    assert!(rig.usable(HERE), "the new senders can be relied on");
    assert_eq!(rig.senders(HERE).list().unwrap().len(), 2);
    drawn.refresh(rig.offer());
    assert_eq!(drawn.shown(Field::From), None);
    assert_eq!(drawn.summary(""), None);
    assert!(nothing_written(&rig.here));
}

/// The same senders in another order leave the review as it was: the
/// press matches, and every address is saved in the order reviewed.
#[test]
fn a_reordered_press_read_matches_in_the_reviewed_order() {
    let (here, frames) = computer();
    let two = [
        sender("mail-a", "work@example.test"),
        sender("mail-b", "home@example.test"),
    ];
    here.replace_reply_when(SENDERS, json!({}), &senders(&two));
    let mut rig = rig(here, &[]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(HERE);
    let mut drawn = form_without_from(rig.offer(), "This computer");
    assert!(drawn.pick(&row(&drawn, Field::From, "All enabled addresses (2)")));
    let review = drawn.review("").unwrap();
    rig.here.replace_reply_when(
        SENDERS,
        json!({}),
        &senders(&[two[1].clone(), two[0].clone()]),
    );
    let attempt = rig.press(&drawn).expect("the press reads");
    rig.answered(attempt);
    let matched = rig.take(attempt).unwrap();
    let addresses: Vec<&str> = matched
        .review()
        .accounts
        .iter()
        .map(|account| match account {
            EmailAccount::Gmail { address, .. } | EmailAccount::AppleMail { address, .. } => {
                address.as_str()
            }
        })
        .collect();
    assert_eq!(addresses, ["work@example.test", "home@example.test"]);
    assert_eq!(matched.review(), &review);
}

/// A change the watch tells of while the press reads ends that read: its
/// reply, even unchanged, can't match, and the read the change starts
/// can't finish the press either. The review stays as drawn, and a new
/// press on it reads again and matches.
#[test]
fn a_watch_change_during_the_press_read_ends_it_and_a_new_press_matches() {
    let (mut rig, frames) = ready_here();
    let mut drawn = form(rig.offer(), "This computer", "fixture@example.test");
    let held = rig.here.pause_reply(SENDERS);
    let attempt = rig.press(&drawn).expect("the press reads");
    frames.send(frame("second")).unwrap();
    rig.until("the press ending", move |s| {
        s.data.email_press(attempt) == Some(PressRead::Retired)
    });
    assert_eq!(rig.why(attempt), Some(Why::WatchChanged));
    let reading = rig.here.clone();
    rig.until("the change's read", move |_| asked(&reading, SENDERS) == 3);
    rig.ready(HERE);
    held.send(()).unwrap();
    rig.idle();
    assert_eq!(rig.state(attempt), Some(PressRead::Retired));
    assert!(rig.take(attempt).is_none());

    drawn.refresh(rig.offer());
    assert!(drawn.shown(Field::From).is_some(), "the same review stands");
    let again = rig.press(&drawn).expect("a new press reads");
    assert_ne!(again, attempt);
    rig.answered(again);
    assert_eq!(rig.state(again), Some(PressRead::Matched));
    assert!(nothing_written(&rig.here));
}

/// A watch that ends while the press reads ends the press: nothing is sent,
/// and the senders can't be relied on until a new watch opens and a read
/// under it answers. Once one does, nothing from the press is read or sent
/// again.
#[test]
fn a_watch_that_ends_during_the_press_read_ends_it_and_nothing_is_replayed() {
    let (here, frames) = computer();
    let next = here.next_live_events(WATCH);
    let mut rig = rig(here, &[]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(HERE);
    let drawn = form(rig.offer(), "This computer", "fixture@example.test");
    let held = rig.here.pause_reply(SENDERS);
    let attempt = rig.press(&drawn).expect("the press reads");
    drop(frames);
    rig.until("the press ending", move |s| {
        s.data.email_press(attempt) == Some(PressRead::Retired)
    });
    assert_eq!(rig.why(attempt), Some(Why::WatchEnded));
    assert!(!rig.usable(HERE));
    held.send(()).unwrap();
    let reopened = rig.here.clone();
    rig.until("a new watch", move |_| watches(&reopened) == 2);
    assert!(!rig.usable(HERE));
    next.send(frame("again")).unwrap();
    rig.ready(HERE);
    rig.idle();
    assert_eq!(asked(&rig.here, SENDERS), 3, "no read again for the press");
    assert_eq!(rig.state(attempt), Some(PressRead::Retired));
    assert!(rig.unspent(&operation(&drawn)));
    assert!(nothing_written(&rig.here));
}

/// A new connection to the computer while the press reads ends the press,
/// and the reply over the old connection counts for nothing.
#[test]
fn a_new_connection_during_the_press_read_ends_it() {
    let (mut rig, _frames) = ready_here();
    let drawn = form(rig.offer(), "This computer", "fixture@example.test");
    let held = rig.here.pause_reply(SENDERS);
    let attempt = rig.press(&drawn).expect("the press reads");
    rig.drop_connection();
    assert_eq!(rig.why(attempt), Some(Why::RouteChanged));
    rig.connect_again();
    held.send(()).unwrap();
    rig.idle();
    assert_eq!(rig.state(attempt), Some(PressRead::Retired));
    assert!(
        rig.senders(HERE).is_pending(),
        "the old reply isn't taken in"
    );
}

/// A move of the Fonso to another of these computers while the press reads
/// ends the press, though the computer it sends through stays the same.
/// The Fonso stays offered, so every choice in the form stays, and a new
/// press on the same review matches. A move away and back before a press's
/// read answers ends that press too: the place it was pressed at returning
/// doesn't bring it back.
#[test]
fn a_fonso_move_ends_the_press_and_keeps_every_choice() {
    let (here, frames) = computer();
    let (workshop, _workshop_frames) = workshop();
    let mut rig = rig(here, &[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.choose(HERE);
    let watching = rig.here.clone();
    rig.until("the watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(HERE);
    let mut drawn = form(rig.offer(), "This computer", "fixture@example.test");
    let review = drawn.review("").unwrap();
    let move_to = |rig: &mut Rig, machines: &'static [&'static str]| {
        rig.rt.update(move |s, _| {
            for machine in machines {
                let asked = vec![(ADA.to_owned(), String::new())];
                s.data.apply_places(asked, Some(vec![place(ADA, machine)]));
            }
        });
    };

    let held = rig.here.pause_reply(SENDERS);
    let attempt = rig.press(&drawn).expect("the press reads");
    move_to(&mut rig, &[WORKSHOP_BOX]);
    assert_eq!(rig.why(attempt), Some(Why::FonsoMoved));
    assert!(
        rig.offer().fonsos.iter().any(|fonso| fonso.agent_id == ADA),
        "Ada is still offered, held on the workshop"
    );
    held.send(()).unwrap();
    rig.idle();
    assert_eq!(rig.state(attempt), Some(PressRead::Retired));
    drawn.refresh(rig.offer());
    assert_eq!(drawn.review(""), Some(review.clone()), "every choice stays");
    let again = rig.press(&drawn).expect("a new press reads");
    rig.answered(again);
    assert_eq!(rig.state(again), Some(PressRead::Matched));
    assert_eq!(rig.take(again).unwrap().rule().computer(), HERE);

    let held = rig.here.pause_reply(SENDERS);
    let away_and_back = rig.press(&drawn).expect("a new press reads");
    move_to(&mut rig, &[HERE, WORKSHOP_BOX]);
    held.send(()).unwrap();
    rig.answered(away_and_back);
    assert_eq!(rig.why(away_and_back), Some(Why::FonsoMoved));
    assert!(rig.take(away_and_back).is_none());
    assert!(nothing_written(&rig.here));
    assert!(nothing_written(&workshop));
}

/// Covering or closing the form ends its press; a reply that comes after
/// counts for nothing.
#[test]
fn a_covered_or_closed_form_ends_its_press() {
    let (mut rig, _frames) = ready_here();
    let drawn = form(rig.offer(), "This computer", "fixture@example.test");
    let held = rig.here.pause_reply(SENDERS);
    let covered = rig.press(&drawn).expect("the press reads");
    rig.rt.update(|s, _| {
        let opening = opening(s);
        s.data.retire_email_presses(opening);
    });
    assert_eq!(rig.why(covered), Some(Why::Closed));
    held.send(()).unwrap();
    rig.idle();
    assert_eq!(rig.state(covered), Some(PressRead::Retired));

    let held = rig.here.pause_reply(SENDERS);
    let closed = rig.press(&drawn).expect("the form shows again");
    rig.rt.update(|s, _| {
        let opening = opening(s);
        s.data.forget_email_opening(opening);
    });
    assert_eq!(rig.state(closed), None, "a closed form's press is let go");
    held.send(()).unwrap();
    rig.idle();
    assert!(rig.take(closed).is_none());
    assert!(nothing_written(&rig.here));
}

/// Nothing a spoiled or contradicting read holds reaches the log: no
/// account, connection, credential, address or connection name, from the
/// reads a watch starts or from a press's. Only that a read failed, or
/// that a press ended without a match, is said.
#[test]
fn nothing_a_read_holds_reaches_the_log() {
    const PRIVATE: &str = "private-7f3a9c";
    let (mut rig, frames) = ready_here();
    let spoiled = senders(&[json!({
        "service": "Gmail",
        "available": true,
        "connection_id": format!("{PRIVATE}-connection"),
        "credential_id": format!("{PRIVATE} credential"),
        "account_id": format!("{PRIVATE}-account"),
        "address": format!("{PRIVATE} @example.test"),
    })]);
    let contradicting = overview(&[(
        "gmail-work",
        &format!("{PRIVATE}-credential"),
        &format!("{PRIVATE} name"),
    )]);
    let good = bytes(&discovery()["reply"]);
    let logged = alfonso_core::log::capture(|| {
        rig.here.replace_reply_when(SENDERS, json!({}), &spoiled);
        frames.send(frame("second")).unwrap();
        rig.until("the spoiled read", |s| {
            senders_in(s, HERE).is_some_and(|senders| senders.is_invalid())
        });
        rig.here.replace_reply_when(SENDERS, json!({}), &good);
        frames.send(frame("third")).unwrap();
        rig.ready(HERE);
        let drawn = form(rig.offer(), "This computer", "fixture@example.test");
        rig.here
            .replace_reply_when(OVERVIEW, json!({}), &contradicting);
        let attempt = rig.press(&drawn).expect("the press reads");
        rig.answered(attempt);
        assert_eq!(rig.why(attempt), Some(Why::ReadFailed));
    });
    assert!(
        logged
            .iter()
            .any(|line| line.contains("ended without a match")),
        "the press's end is logged: {logged:?}"
    );
    assert!(
        logged.iter().all(|line| !line.contains(PRIVATE)),
        "{logged:?}"
    );
}

/// A paired computer whose session is replaced, or whose pairing is
/// replaced by a new link, starts over from nothing: a press made before
/// can't match, and the senders are read anew over what reaches the
/// computer now, never over the old session or link.
#[test]
fn a_replaced_session_or_pairing_reads_the_paired_computer_anew() {
    let (here, _frames) = computer();
    let (workshop, frames) = workshop();
    let after_session = workshop.next_live_events(WATCH);
    let mut rig = rig(here, &[(WORKSHOP, WORKSHOP_BOX, &workshop)]);
    rig.choose(WORKSHOP_BOX);
    let watching = workshop.clone();
    rig.until("the workshop's watch", move |_| watching.watching() == 1);
    frames.send(frame("first")).unwrap();
    rig.ready(WORKSHOP_BOX);
    let drawn = form(rig.offer(), "Workshop", "fixture@example.test");
    let held = workshop.pause_reply(SENDERS);
    let attempt = rig.press(&drawn).expect("the press reads");

    workshop.replace_session();
    rig.until("the press ending", move |s| {
        s.data.email_press(attempt) == Some(PressRead::Retired)
    });
    assert_eq!(rig.why(attempt), Some(Why::RouteChanged));
    held.send(()).unwrap();
    let reopened = workshop.clone();
    rig.until("a watch on the new session", move |_| {
        watches(&reopened) == 2
    });
    assert!(rig.senders(WORKSHOP_BOX).is_pending());
    after_session.send(frame("again")).unwrap();
    rig.ready(WORKSHOP_BOX);
    assert!(rig.take(attempt).is_none());

    let (replacement, replacement_frames) = super::workshop();
    rig.pair(&[(WORKSHOP, WORKSHOP_BOX, &replacement)]);
    let opened = replacement.clone();
    rig.until("a watch over the new link", move |_| opened.watching() == 1);
    assert!(rig.senders(WORKSHOP_BOX).is_pending());
    assert!(!rig.usable(WORKSHOP_BOX));
    let before = asked(&workshop, SENDERS);
    replacement_frames.send(frame("first")).unwrap();
    rig.ready(WORKSHOP_BOX);
    assert_eq!(asked(&replacement, SENDERS), 1);
    rig.idle();
    assert_eq!(asked(&workshop, SENDERS), before, "the old link is let go");
    assert!(nothing_written(&workshop));
    assert!(nothing_written(&replacement));
}

/// The read on its way on `machine`, by its number and its overview's tag,
/// and the number of the watch it was asked under.
fn in_flight(s: &App, machine: &str) -> (u64, OverviewTag, u64) {
    let watched = &s.data.permission_reads.offers.computers[machine];
    let reading = watched.reading.as_ref().expect("a read on its way");
    let watch = watched.watch.as_ref().expect("an open watch").number;
    (reading.serial, reading.tag.clone(), watch)
}

/// An answer giving `rows`, with an overview that failed.
fn answer(rows: &[Value], tag: OverviewTag) -> (Senders, OverviewRead) {
    let failed = PairedError::Failed(PairedFailure::CannotBeReached).into();
    (
        email_senders::reply(Ok(senders(rows))),
        OverviewRead::reply(tag, Err(failed)),
    )
}

/// How many senders the offer shows for this computer.
fn listed(s: &App) -> usize {
    senders_in(s, HERE)
        .and_then(|senders| senders.list().map(<[_]>::len))
        .expect("a list")
}

/// A change the watch tells of holds every press back until the read it
/// starts is taken in; the senders stay drawn meanwhile. A press after
/// that reads what is there now, and no read begun earlier undoes what it
/// read.
#[test]
fn a_change_holds_presses_back_until_its_read_and_nothing_older_undoes_a_newer_read() {
    let (mut rig, frames) = ready_here();
    let drawn = form(rig.offer(), "This computer", "fixture@example.test");
    let held = rig.here.pause_reply(OVERVIEW);
    frames.send(frame("changed")).unwrap();
    let reading = rig.here.clone();
    rig.until("the change's read", move |_| asked(&reading, OVERVIEW) == 2);
    let two = senders(&[
        discovery()["reply"]["senders"][0].clone(),
        sender("gmail-home", "home@example.test"),
    ]);
    rig.here.replace_reply_when(SENDERS, json!({}), &two);
    assert!(!rig.usable(HERE), "the change hasn't been read yet");
    assert_eq!(rig.press(&drawn), None);
    assert_eq!(asked(&rig.here, SENDERS), 2, "no read for that press");
    assert_eq!(listed(&rig.rt.state), 1, "the senders stay drawn");

    held.send(()).unwrap();
    rig.ready(HERE);
    assert_eq!(listed(&rig.rt.state), 1, "the change's read, asked before");
    let attempt = rig.press(&drawn).expect("the press reads");
    rig.answered(attempt);
    assert_eq!(rig.why(attempt), Some(Why::Changed));
    assert_eq!(listed(&rig.rt.state), 2);
    rig.idle();
    assert_eq!(listed(&rig.rt.state), 2, "nothing older undoes it");
    assert!(rig.usable(HERE));
    assert!(nothing_written(&rig.here));
}

/// A change and the answer to the read before it can reach the window in
/// either order before the next poll starts the change's read. An answer
/// that comes after the change is dropped, so the senders drawn stay as
/// they were; one that comes before is taken in, and the change still holds
/// presses back. Either way only the change's own read lets a press read.
#[test]
fn an_answer_and_a_change_in_either_order_leave_only_the_newest_read() {
    let (mut rig, frames) = ready_here();
    let two = [
        discovery()["reply"]["senders"][0].clone(),
        sender("gmail-home", "home@example.test"),
    ];

    // The answer comes after the change, before the change's read begins.
    let held = rig.here.pause_reply(OVERVIEW);
    frames.send(frame("second")).unwrap();
    let reading = rig.here.clone();
    rig.until("the second read", move |_| asked(&reading, OVERVIEW) == 2);
    let late = two.clone();
    rig.rt.update(move |s, _| {
        let (serial, tag, watch) = in_flight(s, HERE);
        let (senders, overview) = answer(&late, tag);
        watch_event(&mut s.data, HERE, watch, Event::Frame);
        read_landed(&mut s.data, HERE, serial, senders, overview);
        assert_eq!(listed(s), 1, "an answer from before the change is dropped");
        assert!(!s.data.email_senders_usable(HERE));
    });
    rig.ready(HERE);
    assert_eq!(asked(&rig.here, SENDERS), 3, "the change's own read");
    held.send(()).unwrap();
    rig.idle();
    assert_eq!(listed(&rig.rt.state), 1);
    assert!(rig.usable(HERE));

    // The answer comes first, then the change.
    let held = rig.here.pause_reply(OVERVIEW);
    frames.send(frame("fourth")).unwrap();
    let reading = rig.here.clone();
    rig.until("the fourth read", move |_| asked(&reading, OVERVIEW) == 4);
    let early = two.clone();
    rig.rt.update(move |s, _| {
        let (serial, tag, watch) = in_flight(s, HERE);
        let (senders, overview) = answer(&early, tag);
        read_landed(&mut s.data, HERE, serial, senders, overview);
        assert_eq!(listed(s), 2, "an answer before the change is taken in");
        watch_event(&mut s.data, HERE, watch, Event::Frame);
        assert_eq!(listed(s), 2, "and stays drawn");
        assert!(
            !s.data.email_senders_usable(HERE),
            "the change holds presses"
        );
    });
    rig.until("the change's own read", |s| {
        s.data.email_senders_usable(HERE) && listed(s) == 1
    });
    held.send(()).unwrap();
    rig.idle();
    assert_eq!(listed(&rig.rt.state), 1);
    assert_eq!(asked(&rig.here, SENDERS), 5);
}

/// Two forms' presses read at once. The later read answers first and is
/// taken in; the earlier one, answering after, gave senders the later read
/// no longer saw: it changes nothing offered and ends without a match, and
/// the later press's match still stands.
#[test]
fn an_earlier_press_read_answering_later_changes_nothing() {
    let (mut rig, _frames) = ready_here();
    let drawn = form(rig.offer(), "This computer", "fixture@example.test");
    let second = Opening {
        window: rig.rt.state.windows.first_id(),
        opening: 2,
    };
    rig.rt.update(move |s, _| {
        assert!(s.data.choose_email_computer(second, Some(HERE)));
    });
    let good = bytes(&discovery()["reply"]);
    let two = senders(&[
        discovery()["reply"]["senders"][0].clone(),
        sender("gmail-home", "home@example.test"),
    ]);
    rig.here.replace_reply_when(SENDERS, json!({}), &two);
    let earlier_held = rig.here.pause_reply(SENDERS);
    let earlier = rig.press(&drawn).expect("the first form's press reads");
    let reading = rig.here.clone();
    rig.until("the earlier read", move |_| asked(&reading, SENDERS) == 2);
    rig.here.replace_reply_when(SENDERS, json!({}), &good);
    let later = rig
        .press_in(second, &drawn)
        .expect("the second form's press reads");
    rig.answered(later);
    assert_eq!(rig.state(later), Some(PressRead::Matched));

    earlier_held.send(()).unwrap();
    rig.answered(earlier);
    assert_eq!(rig.why(earlier), Some(Why::Changed));
    assert_eq!(listed(&rig.rt.state), 1, "the later read's senders stand");
    assert!(rig.usable(HERE));
    let matched = rig.take(later).expect("the later press's match");
    assert!(matched.stands(&rig.rt.state.data));
    assert!(nothing_written(&rig.here));
}
