//! The last step of a paired change once its first checks have passed. A
//! success is read by its operation's own decoder before the conflict key
//! settles; a change not yet sent stops when the app sees its review or
//! reads lapse, with the session and offers still current; and Stop goes to
//! the computer the move started on, over the link it was captured on,
//! whoever holds the Alfonso now.

use std::cell::Cell;

use alfonso_core::panes::details_dialog::shown_source::ComputerLink;
use subc_client_rs::CallError;

use super::*;

const FOLDERS: &str = include_str!("../../../../fixtures/paired-app-actions-v1/folders.json");
/// Fonsos and Projects' recorded removal: of this root, from `PROJECT`.
const RECORDED_ROOT: &str = "/holder/second";
const REMOVED: usize = 5;

thread_local! {
    /// Whether the reads a test's change depends on still hold.
    static READS_HOLD: Cell<bool> = const { Cell::new(true) };
}

fn reads_hold(_: &App, _: &Review<WindowId>) -> bool {
    READS_HOLD.get()
}

fn conflict_of(w: &Paired, key: &ConflictKey, own: Option<&str>) -> Conflict {
    w.rt.state.data.details_actions.in_flight.conflict(key, own)
}

/// Opens a second window on the Alfonso's details, settled for presses.
fn second_window(w: &mut Paired) -> WindowId {
    w.rt.update(|s, _| {
        s.open_test_window("b");
        let b = s.windows.id_of(Some("b"));
        *s.windows.get_mut(b).gate = Gate::settled(crate::gate::now(s));
    });
    open_in(w, Some("b"));
    window(w, Some("b"))
}

fn preview(work: &OpenWork) -> Subject<'_> {
    Subject {
        reads: Reads {
            work: Some(work),
            ..Reads::default()
        },
        ..Subject::default()
    }
}

const NO_WORK: OpenWork = OpenWork {
    open_work: Vec::new(),
    total: 0,
};

#[test]
fn a_success_is_read_by_its_decoder_before_the_key_settles() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let method = ProjectRemoveRoot.name();
    let removed = recorded_reply(FOLDERS, REMOVED);
    workshop.reply_when(method, json!({"root": RECORDED_ROOT}), removed.clone());
    // A success that names another root, and one no decoder can read.
    workshop.reply_when(method, json!({"root": ROOT}), removed);
    workshop.reply_when(
        method,
        json!({"root": NOTES}),
        br#"{"result":{"surprise":true}}"#.to_vec(),
    );
    let which = window(&w, None);

    let pressed = press(
        &mut w,
        which,
        Action::Remove,
        &removable(RECORDED_ROOT),
        Press::Direct,
    )
    .unwrap();
    let change = removal(pressed, RECORDED_ROOT, "recorded");
    let key = change.key.clone();
    send(&mut w, change);
    let ended = outcomes(&mut w, 1);
    assert!(
        matches!(
            &ended[..],
            [(_, Outcome::Done(Done::RootRemoved(removed)))] if removed.root == RECORDED_ROOT
        ),
        "{ended:?}"
    );
    assert_eq!(conflict_of(&w, &key, None), Conflict::Clear);

    for (root, attempt) in [(ROOT, "another root"), (NOTES, "unreadable")] {
        let pressed = press(
            &mut w,
            which,
            Action::Remove,
            &removable(root),
            Press::Direct,
        )
        .unwrap_or_else(|| panic!("the {attempt} removal can be pressed"));
        let change = removal(pressed, root, attempt);
        let key = change.key.clone();
        send(&mut w, change);
        assert_eq!(outcomes(&mut w, 1), [(attempt.into(), Outcome::Uncertain)]);
        // It may have removed the root: its key stays held for a read to
        // settle, and no other removal of it can be pressed.
        assert_eq!(conflict_of(&w, &key, None), Conflict::OtherAttempt);
        assert!(!enabled(&w, Action::Remove, &removable(root)));
    }
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 3);
}

#[test]
fn an_unsent_retry_of_an_unanswered_retirement_keeps_its_key() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let (asked, _open) = here_registry(&mut w, || {
        Err(CallError::OutcomeUnknown(Box::new(std::io::Error::other(
            "the registry's answer was lost",
        ))))
    });
    let which = window(&w, None);
    let work = NO_WORK;
    let first = press(
        &mut w,
        which,
        Action::RetireHold,
        &preview(&work),
        Press::Direct,
    )
    .unwrap();
    let change = retirement(first, "retire-1");
    let key = change.key.clone();
    send(&mut w, change);
    assert_eq!(
        outcomes(&mut w, 1),
        [("retire-1".into(), Outcome::Uncertain)]
    );
    assert_eq!(asked.lock().unwrap().len(), 1);
    assert!(!enabled(&w, Action::RetireHold, &preview(&work)));

    // The person retries the same request, and a read it depends on goes
    // before it leaves.
    let again = Subject {
        own: Some("retire-1"),
        ..preview(&work)
    };
    let retry = press(&mut w, which, Action::RetireHold, &again, Press::Direct).unwrap();
    let mut fewer = DETAILS_OFFERS.to_vec();
    fewer.retain(|op| *op != CoreAgentOpenWork);
    workshop.offer(&fewer);
    send(&mut w, retirement(retry, "retire-1"));
    assert_eq!(
        outcomes(&mut w, 1),
        [("retire-1".into(), Outcome::Unsent(Unsent::NotShared))]
    );
    // That proves nothing about the first sending, whose key stays held.
    assert_eq!(conflict_of(&w, &key, None), Conflict::OtherAttempt);
    assert_eq!(
        conflict_of(&w, &key, Some("retire-1")),
        Conflict::SameUnansweredRequest
    );
    assert_eq!(asked.lock().unwrap().len(), 1);
}

#[test]
fn a_held_removal_stops_when_its_reads_or_review_lapse_before_it_leaves() {
    READS_HOLD.set(true);
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let which = window(&w, None);
    // The second window keeps the workshop's offers observed while the
    // first one's dialog closes.
    second_window(&mut w);

    workshop.hold_changes();
    let pressed = press(
        &mut w,
        which,
        Action::Remove,
        &removable(ROOT),
        Press::Direct,
    )
    .unwrap();
    send(
        &mut w,
        Change {
            reads: reads_hold,
            ..removal(pressed, ROOT, "reads")
        },
    );
    w.until("the removal held before its last checks", |_| {
        workshop.changes_waiting() == 1
    });
    READS_HOLD.set(false);
    w.until("the removal stopped", |rt| {
        rt.state.data.details_actions.waiting() == 0
    });
    workshop.release_changes();
    assert_eq!(
        outcomes(&mut w, 1),
        [("reads".into(), Outcome::Unsent(Unsent::Reads))]
    );
    READS_HOLD.set(true);

    workshop.hold_changes();
    let pressed = press(
        &mut w,
        which,
        Action::Remove,
        &removable(NOTES),
        Press::Direct,
    )
    .unwrap();
    send(&mut w, removal(pressed, NOTES, "review"));
    w.until("the removal held before its last checks", |_| {
        workshop.changes_waiting() == 1
    });
    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.until("the removal stopped", |rt| {
        rt.state.data.details_actions.waiting() == 0
    });
    // The reviewed session and its offers are still current.
    assert!(offered(&w.rt, 1));
    workshop.release_changes();
    assert_eq!(
        outcomes(&mut w, 1),
        [("review".into(), Outcome::Unsent(Unsent::Lapsed))]
    );
    w.idle();
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
}

#[test]
fn a_held_retirement_stops_when_its_reads_or_review_lapse_before_this_computer_is_asked() {
    READS_HOLD.set(true);
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let (asked, open) = here_registry(&mut w, disposed);
    let which = window(&w, None);
    let b = second_window(&mut w);
    let work = NO_WORK;
    open.send_replace(false);

    let pressed = press(
        &mut w,
        b,
        Action::RetireHold,
        &preview(&work),
        Press::Direct,
    )
    .unwrap();
    send(
        &mut w,
        Change {
            reads: reads_hold,
            ..retirement(pressed, "reads")
        },
    );
    READS_HOLD.set(false);
    w.until("the retirement stopped", |rt| {
        rt.state.data.details_actions.waiting() == 0
    });
    open.send_replace(true);
    assert_eq!(
        outcomes(&mut w, 1),
        [("reads".into(), Outcome::Unsent(Unsent::Reads))]
    );
    READS_HOLD.set(true);

    open.send_replace(false);
    let pressed = press(
        &mut w,
        which,
        Action::RetireHold,
        &preview(&work),
        Press::Direct,
    )
    .unwrap();
    send(&mut w, retirement(pressed, "review"));
    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.until("the retirement stopped", |rt| {
        rt.state.data.details_actions.waiting() == 0
    });
    assert!(offered(&w.rt, 1));
    open.send_replace(true);
    assert_eq!(
        outcomes(&mut w, 1),
        [("review".into(), Outcome::Unsent(Unsent::Lapsed))]
    );
    w.idle();
    assert!(asked.lock().unwrap().is_empty());
    assert_eq!(writes(&workshop, AgentDispose), 0);
    assert_eq!(writes(&w.here, AgentDispose), 0);
}

fn stop(origin: &ComputerLink) -> Subject<'_> {
    Subject {
        reads: Reads {
            stoppable: true,
            ..Reads::default()
        },
        origin: Some(origin),
        ..Subject::default()
    }
}

fn abort(pressed: Pressed, origin: &ComputerLink) -> Change {
    Change {
        key: Action::Stop
            .conflict_key(&origin.pair, &pressed.review.agent, None)
            .unwrap(),
        pressed,
        destination: Destination::Origin(origin.clone()),
        op: AgentMoveAbort,
        params: json!({"cut_id": "22222222222222222222222222222222", "request_key": "abort"}),
        options: call_options(),
        attempt: "move-1".into(),
        reads: |_, _| true,
    }
}

#[test]
fn stop_goes_to_the_computer_the_move_started_on_whoever_holds_the_alfonso_now() {
    let (mut w, workshop) = on_workshop(Some(DETAILS_OFFERS), Some(ready()));
    let agent = w.agent.clone();
    let shed = computer(&[&agent]);
    let which = window(&w, None);
    let ShownSource::Paired(holder) = review(&w, which).source else {
        panic!("held on the workshop");
    };
    let generation =
        w.rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .unwrap()
            .number;
    // The move started on the workshop, over its link now.
    let origin = ComputerLink {
        pair: holder.pair(),
        generation,
    };
    let followed = origin.clone();
    let following = agent.clone();
    w.rt.update(move |s, _| {
        crate::shown::Shown::apply(&mut s.data.details_actions, |held| {
            held.follow_origin(&following, followed)
        });
    });
    let any_write = |recorder: &Recorder| recorder.asked().iter().any(|asked| asked.write);

    // The shed takes the Alfonso over.
    let both = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    w.hold_elsewhere(&agent, &both, (SHED_BOX, "Shed"));
    w.until("the shed holding it", |rt| {
        matches!(rt.state.data.shown_source(&agent), ShownSource::Paired(holder) if holder.fingerprint == SHED)
    });
    w.idle();
    assert!(
        offered(&w.rt, 1),
        "the workshop's offers are still observed"
    );
    assert!(enabled(&w, Action::Stop, &stop(&origin)));
    let pressed = press(&mut w, which, Action::Stop, &stop(&origin), Press::Direct).unwrap();
    send(&mut w, abort(pressed, &origin));
    outcomes(&mut w, 1);
    assert_eq!(writes(&workshop, AgentMoveAbort), 1);
    assert!(!any_write(&shed));

    // Then this computer holds it.
    w.hold_here(&agent);
    w.until("this computer holding it", |rt| {
        rt.state.data.shown_source(&agent) == ShownSource::Local
    });
    w.idle();
    assert!(enabled(&w, Action::Stop, &stop(&origin)));
    let pressed = press(&mut w, which, Action::Stop, &stop(&origin), Press::Direct).unwrap();
    send(&mut w, abort(pressed.clone(), &origin));
    outcomes(&mut w, 1);
    assert_eq!(writes(&workshop, AgentMoveAbort), 2);
    assert!(!any_write(&shed));
    assert!(!any_write(&w.here));

    // The workshop's link is replaced. Nothing goes over the new link until
    // a fresh status read there captures the move on it.
    let replacement = computer(&[]);
    replacement.offer(DETAILS_OFFERS);
    let relinked = Arc::clone(&replacement);
    let kept = Arc::clone(&shed);
    w.rt.update(move |s, _| {
        s.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX), (SHED, SHED_BOX)],
            [
                (WORKSHOP.to_owned(), Some(relinked.link())),
                (SHED.to_owned(), Some(kept.link())),
            ],
        );
    });
    w.until("the workshop's new link", |rt| {
        rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .is_some_and(|link| link.number != generation)
    });
    assert_eq!(
        control(&w, which, Action::Stop, &stop(&origin)),
        Some(Control::Button { enabled: false })
    );
    assert!(press(&mut w, which, Action::Stop, &stop(&origin), Press::Direct).is_none());
    send(&mut w, abort(pressed, &origin));
    assert_eq!(
        outcomes(&mut w, 1),
        [("move-1".into(), Outcome::Unsent(Unsent::NoLink))]
    );
    w.idle();
    assert_eq!(writes(&workshop, AgentMoveAbort), 2);
    assert!(!any_write(&replacement));

    // Once the move is no longer followed, nothing needs the workshop.
    let forgotten = origin.clone();
    w.rt.update(move |s, _| {
        crate::shown::Shown::apply(&mut s.data.details_actions, |held| {
            held.forget_origin(&agent, &forgotten)
        });
    });
    w.until("the workshop no longer observed", |rt| {
        !rt.state
            .data
            .details_actions
            .offers
            .watched()
            .contains(WORKSHOP)
    });
}
