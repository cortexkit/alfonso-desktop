use std::time::Instant;

use serde_json::json;

use super::super::super::remote_actions::Pair;
use super::super::{Action, Here, Row, Shown};
use super::*;
use crate::model::Place;

const AGENT: &str = "agent_0000000000000042";
const CUT: &str = "22222222222222222222222222222222";
const HERE_BOX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const STUDIO: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
const OFFICE: &str = "cccccccccccccccccccccccccccccccc";

fn studio(generation: u64) -> Origin {
    Origin {
        link: ComputerLink {
            pair: Pair {
                member: STUDIO.into(),
                fingerprint: "studio-fingerprint".into(),
                pairing_id: None,
            },
            generation,
        },
        name: Some("Studio".into()),
    }
}

/// A source record of the move, at `step`, going to `peer`.
fn record(step: &str, peer: &str, side: &str) -> Move {
    serde_json::from_value(json!({
        "cut_id": CUT, "agent_id": AGENT, "side": side, "peer": peer,
        "peer_name": if peer == HERE_BOX { "Desk" } else { "Office" },
        "step": step, "status": null, "hold": null, "abort_requested": null,
        "reason": null, "warnings": [], "losses": [],
    }))
    .unwrap()
}

fn place(status: &str, holder: &str, stale: bool) -> Place {
    serde_json::from_value(json!({
        "agent_id": AGENT, "status": status, "holder_name": "Studio",
        "holder_box": holder, "archive_id": null, "archived_on": null,
        "archived_on_name": null, "stale": stale, "moving": null,
    }))
    .unwrap()
}

fn row<'a>(follow: &'a Follow, place: Option<&'a Place>, names: &'a ModuleNames) -> Row<'a> {
    Row {
        name: "Alba",
        here: Here::this(),
        this_name: Some("Desk"),
        computers: Default::default(),
        this_member: Some(HERE_BOX),
        place,
        follow,
        away: false,
        names,
    }
}

/// A dialog that follows a move this app started on the studio, over its
/// link of `generation`, at `step`, going to `peer`.
fn from_studio(step: &str, peer: &str, generation: u64) -> Follow {
    let mut follow = Follow::showing(record(step, peer, SOURCE));
    follow.adopt(studio(generation));
    follow
}

fn listing(moves: &[Move], unreadable: usize) -> wire::Listing {
    wire::Listing {
        moves: moves.to_vec(),
        unreadable,
    }
}

#[test]
fn a_reopened_move_can_end_from_the_source_list_even_if_status_is_unavailable() {
    let ended = record("aborted", HERE_BOX, SOURCE);
    let mut other = ended.clone();
    other.cut_id = "a".repeat(32);
    let mut elsewhere = studio(4);
    elsewhere.link.pair.member = OFFICE.into();
    for (holder, list, expected) in [
        (studio(4), listing(&[], 0), false),
        (studio(4), listing(&[other], 0), false),
        (
            studio(4),
            listing(&[ended.clone(), record("preparing", HERE_BOX, SOURCE)], 0),
            false,
        ),
        (
            studio(4),
            listing(&[record("aborted", HERE_BOX, "receiver")], 0),
            false,
        ),
        (elsewhere, listing(std::slice::from_ref(&ended), 0), false),
        (studio(3), listing(std::slice::from_ref(&ended), 0), false),
        (studio(4), listing(std::slice::from_ref(&ended), 1), false),
        (studio(4), listing(std::slice::from_ref(&ended), 0), true),
    ] {
        let mut follow = Follow::default();
        follow.resume(studio(4), Some(CUT.into()), Some("Desk".into()));
        follow.queue_check(holder);
        let calls = follow.reads_at(AGENT, false, true, Instant::now());
        assert_eq!(calls.len(), 2);
        assert!(!follow.read_on(AGENT, Err(Failure::Unanswered), Some(4)));
        assert!(follow.checked(AGENT, Ok(list)));
        assert_eq!(follow.record().is_some_and(|r| r == &ended), expected);
        if expected {
            assert!(!follow.read_on(AGENT, Ok(record("preparing", HERE_BOX, SOURCE)), Some(4)));
            assert_eq!(follow.record().unwrap().step, "aborted");
        }
    }
}

#[test]
fn the_holders_list_leaves_out_the_holder_and_keeps_this_computer() {
    let targets: Targets = serde_json::from_value(json!({
        "agent_id": AGENT,
        "targets": [
            {"box": HERE_BOX, "can_take": true, "name": "Desk", "reasons": []},
            {"box": STUDIO, "can_take": true, "name": "Studio", "reasons": []},
            {"box": OFFICE, "can_take": false, "name": "Office", "reasons": []},
        ],
    }))
    .unwrap();
    let tiles = holder_tiles(
        &targets,
        STUDIO,
        &Default::default(),
        &ModuleNames::default(),
    );
    let members: Vec<&str> = tiles.iter().map(|tile| tile.member.as_str()).collect();
    assert_eq!(members, [HERE_BOX, OFFICE]);
    assert!(tiles[0].enabled, "this computer can take it");
    assert!(
        !tiles[1].enabled,
        "a computer that can't take it is never picked"
    );
    assert_eq!(
        sentence_from("Alba", "Studio", "Desk"),
        "Move Alba from Studio to Desk. This computer asks you to verify it\u{2019}s you."
    );
}

#[test]
fn a_fresh_opening_follows_the_one_move_leaving_the_holder_and_passes_over_a_receiver() {
    let mut follow = Follow::default();
    assert!(follow.check_unasked());
    assert!(follow.queue_check(studio(4)));
    let reads = follow.reads_at(AGENT, false, true, Instant::now());
    assert_eq!(reads, [(wire::moves(AGENT), At::Holder)]);
    let mut decoy = record("preparing", STUDIO, "receiver");
    decoy.cut_id = "9".repeat(32);
    follow.checked(
        AGENT,
        Ok(listing(&[decoy, record("sealed", OFFICE, SOURCE)], 0)),
    );
    assert!(follow.following());
    assert!(!follow.ambiguous());
    assert!(!follow.source_clear(), "a move under way: no new start");
    assert_eq!(follow.origin(), Some(&studio(4)));
    follow.status_due = true;
    let reads = follow.reads_at(AGENT, false, true, Instant::now());
    assert_eq!(
        reads,
        [(wire::status(AGENT, CUT), At::Origin(studio(4).link.clone()))]
    );
}

#[test]
fn a_move_found_in_both_lists_or_near_unreadable_rows_offers_nothing() {
    let names = ModuleNames::default();
    let held = place("held_elsewhere", STUDIO, false);
    // Found on the holder, then in this computer's list as well.
    let mut both = Follow::default();
    both.queue_check(studio(1));
    both.reads_at(AGENT, false, true, Instant::now());
    both.checked(AGENT, Ok(listing(&[record("sealed", OFFICE, SOURCE)], 0)));
    both.find_due = true;
    both.reads_at(AGENT, false, true, Instant::now());
    both.found_here(AGENT, Ok(listing(&[record("sealed", OFFICE, SOURCE)], 0)));
    assert!(both.ambiguous());
    let shown = row(&both, Some(&held), &names);
    assert!(!shown.can_stop());
    let Shown::Moving { action, .. } = shown.shown() else {
        panic!("moving")
    };
    assert_eq!(
        action,
        Some(Action::Paused(
            "Your answer may not have reached Studio.".into()
        ))
    );

    // Nothing found, but a row couldn't be read.
    let mut unreadable = Follow::default();
    unreadable.queue_check(studio(1));
    unreadable.reads_at(AGENT, false, true, Instant::now());
    unreadable.checked(AGENT, Ok(listing(&[], 1)));
    assert!(unreadable.ambiguous());
    assert!(!unreadable.source_clear());
    assert!(matches!(
        row(&unreadable, Some(&held), &names).shown(),
        Shown::Unsure { title, .. } if title == "Studio"
    ));

    // Two moves of it on the holder.
    let mut two = Follow::default();
    two.queue_check(studio(1));
    two.reads_at(AGENT, false, true, Instant::now());
    let mut second = record("sealed", OFFICE, SOURCE);
    second.cut_id = "3".repeat(32);
    two.checked(
        AGENT,
        Ok(listing(&[record("sealed", OFFICE, SOURCE), second], 0)),
    );
    assert!(two.ambiguous());
    assert!(!two.following());
}

#[test]
fn stop_is_offered_before_the_handover_and_not_after_it() {
    let names = ModuleNames::default();
    // Going to this computer, then to a third.
    for (peer, handed_to) in [
        (HERE_BOX, place("held_here", HERE_BOX, false)),
        (OFFICE, place("held_elsewhere", OFFICE, false)),
    ] {
        let follow = from_studio("published", peer, 1);
        let before = place("held_elsewhere", STUDIO, false);
        assert!(row(&follow, Some(&before), &names).can_stop());
        let Shown::Moving { action, steps, .. } = row(&follow, Some(&before), &names).shown()
        else {
            panic!("moving")
        };
        assert_eq!(action, Some(Action::Stop));
        assert_eq!(steps[4].words, "Clearing its copy on Studio");

        assert!(!row(&follow, Some(&handed_to), &names).can_stop());
        let Shown::Moving { action, .. } = row(&follow, Some(&handed_to), &names).shown() else {
            panic!("moving")
        };
        assert!(matches!(action, Some(Action::Late(_))), "{action:?}");

        // A place not confirmed says nothing either way.
        let stale = place("held_elsewhere", STUDIO, true);
        assert!(!row(&follow, Some(&stale), &names).can_stop());
        let Shown::Moving { action, .. } = row(&follow, Some(&stale), &names).shown() else {
            panic!("moving")
        };
        assert_eq!(action, None);
    }
    // The ending names the computer it left.
    let stopped = from_studio("aborted", OFFICE, 1);
    let Shown::Stopped { first, .. } = row(&stopped, None, &names).shown() else {
        panic!("stopped")
    };
    assert_eq!(first, "Alba stays on Studio and works as before.");
}

#[test]
fn a_new_link_to_the_same_pair_reads_afresh_before_stop_returns_and_old_frames_drop() {
    let names = ModuleNames::default();
    let before = place("held_elsewhere", STUDIO, false);
    let mut follow = from_studio("sealed", OFFICE, 1);
    follow.status_due = true;
    let reads = follow.reads_at(AGENT, false, true, Instant::now());
    assert_eq!(reads[0].1, At::Origin(studio(1).link.clone()));
    // The link is replaced while that read is out; nothing is read over
    // the new one until its offers are known.
    assert!(follow.observe_origin(Link::Waiting));
    assert!(!follow.reads_due(false));
    assert!(!row(&follow, Some(&before), &names).can_stop());
    assert!(follow.observe_origin(Link::New(2)));
    assert!(!row(&follow, Some(&before), &names).can_stop());
    let Shown::Moving { action, .. } = row(&follow, Some(&before), &names).shown() else {
        panic!("moving")
    };
    assert_eq!(
        action,
        Some(Action::Paused("Checking with Studio\u{2026}".into()))
    );
    let reads = follow.reads_at(AGENT, false, true, Instant::now());
    assert_eq!(reads[0].1, At::Origin(studio(2).link.clone()));
    // A frame over the old link is dropped.
    assert!(!follow.read_on(AGENT, Ok(record("published", OFFICE, SOURCE)), Some(1)));
    assert_eq!(follow.relinking(), Some(2));
    assert!(follow.read_on(AGENT, Ok(record("sealed", OFFICE, SOURCE)), Some(2)));
    assert_eq!(follow.relinking(), None);
    assert_eq!(follow.origin().unwrap().link.generation, 2);
    assert!(row(&follow, Some(&before), &names).can_stop());

    // Paired again, or gone: nothing is read and Stop stays off.
    follow.observe_origin(Link::Gone);
    assert!(follow.origin_lost());
    follow.status_due = true;
    assert!(!follow.reads_due(false));
    assert!(
        follow
            .reads_at(AGENT, false, true, Instant::now())
            .is_empty()
    );
    let Shown::Moving { action, .. } = row(&follow, Some(&before), &names).shown() else {
        panic!("moving")
    };
    assert_eq!(
        action,
        Some(Action::Paused(
            "Studio can\u{2019}t be reached right now.".into()
        ))
    );
}

#[test]
fn a_status_asked_before_a_stop_never_undoes_the_stop() {
    let names = ModuleNames::default();
    let before = place("held_elsewhere", STUDIO, false);
    let mut follow = from_studio("sealed", OFFICE, 1);
    follow.status_due = true;
    follow.reads_at(AGENT, false, true, Instant::now());
    let (_, stop) = follow.stop(AGENT, false, || "abort".into()).unwrap();
    follow.pressed(&stop);
    follow.stopped(Ok(record("aborted", OFFICE, SOURCE)));
    // The read asked before the stop lands after it.
    assert!(!follow.read_on(AGENT, Ok(record("sealed", OFFICE, SOURCE)), Some(1)));
    assert!(matches!(
        row(&follow, Some(&before), &names).shown(),
        Shown::Stopped { .. }
    ));
    assert!(!row(&follow, Some(&before), &names).can_stop());
    // A later read can't undo the ending either.
    follow.status_due = true;
    follow.reads_at(AGENT, false, true, Instant::now());
    assert!(!follow.read_on(AGENT, Ok(record("sealed", OFFICE, SOURCE)), Some(1)));
    assert!(follow.stop(AGENT, false, || "again".into()).is_none());
}

#[test]
fn a_start_never_sent_says_so_only_on_its_own_choice() {
    let mut follow = Follow::default();
    let mut picker = Picker::default();
    let request = wire::start(AGENT, OFFICE, "key-1");
    picker.start(&mut follow, &request, "Office");
    follow.start_unsent(Some(&mut picker), Some(NOT_STARTED.into()));
    assert!(!follow.starting());
    assert!(!picker.sending());
    assert_eq!(
        picker.note_at("Alba", "Studio", &ModuleNames::default()),
        Some(NOT_STARTED.into())
    );
    // The key stays for an explicit retry of the same computer.
    assert_eq!(follow.start_key(), Some((OFFICE, "key-1")));
}

/// The move's source record, with the start's request key.
fn keyed(step: &str, peer: &str, key: &str) -> Move {
    let mut record = record(step, peer, SOURCE);
    record.request_key = Some(key.into());
    record
}

#[test]
fn a_lost_start_is_followed_only_when_its_own_record_is_found_where_it_was_sent() {
    let mut follow = Follow::default();
    let mut picker = Picker::default();
    picker.start(&mut follow, &wire::start(AGENT, OFFICE, "key-1"), "Office");
    follow.started(Some(&mut picker), Err(Failure::Unanswered));
    follow.lost_start(studio(1));
    assert!(follow.lost());
    let reads = follow.reads_at(AGENT, false, true, Instant::now());
    assert_eq!(
        reads,
        [(wire::moves(AGENT), At::Origin(studio(1).link.clone()))]
    );
    // Another key, another computer, a row that couldn't be read, or a
    // list over another link: none of them is the start.
    for listing in [
        listing(&[keyed("sealed", OFFICE, "key-2")], 0),
        listing(&[keyed("sealed", HERE_BOX, "key-1")], 0),
        listing(&[keyed("sealed", OFFICE, "key-1")], 1),
    ] {
        follow.origin_finding = true;
        assert_eq!(follow.found_at_origin(AGENT, Ok(listing), 1), None);
        assert!(follow.lost());
        assert!(!follow.following());
    }
    follow.origin_finding = true;
    let found = listing(&[keyed("sealed", OFFICE, "key-1")], 0);
    assert_eq!(follow.found_at_origin(AGENT, Ok(found.clone()), 2), None);
    assert_eq!(
        follow.found_at_origin(AGENT, Ok(found), 1).as_deref(),
        Some(CUT)
    );
    assert!(follow.following());
    assert!(!follow.lost());
    assert_eq!(follow.origin(), Some(&studio(1)));
    assert_eq!(follow.start_key(), None);
}

#[test]
fn a_lost_stop_is_settled_only_by_a_record_that_shows_how_it_went() {
    let mut follow = from_studio("sealed", OFFICE, 1);
    let (_, stop) = follow.stop(AGENT, false, || "stop-1".into()).unwrap();
    follow.pressed(&stop);
    follow.stopped(Err(Failure::Unanswered));
    assert_eq!(follow.uncertain_abort(), Some("stop-1"));
    // Still running as before, or another move: nothing proven.
    assert!(!follow.proves_abort(AGENT, &record("sealed", OFFICE, SOURCE)));
    let mut other = record("aborted", OFFICE, SOURCE);
    other.cut_id = "4".repeat(32);
    assert!(!follow.proves_abort(AGENT, &other));
    // Asked to stop, or ended: settled.
    let mut asked = record("sealed", OFFICE, SOURCE);
    asked.abort_requested = Some(wire::AbortRequested {
        reason: Some("operator".into()),
    });
    assert!(follow.proves_abort(AGENT, &asked));
    assert!(follow.proves_abort(AGENT, &record("released", OFFICE, SOURCE)));
    follow.abort_settled();
    assert_eq!(follow.uncertain_abort(), None);
}

/// The computer a move leaves takes another try of a stuck stop only from its
/// own app. For a move from a paired one the row says so and offers none; a
/// move from this computer keeps its button.
#[test]
fn a_stuck_stop_of_a_paired_computers_move_is_tried_again_only_there() {
    let names = ModuleNames::default();
    let mut stuck = record("sealed", OFFICE, SOURCE);
    stuck.status = Some(wire::ABORT_STUCK.into());
    stuck.abort_requested = Some(wire::AbortRequested {
        reason: Some("operator".into()),
    });
    let mut follow = Follow::showing(stuck);
    let here = follow.retry(AGENT, || "retry-1".into());
    assert!(here.is_some(), "from this computer");
    follow.adopt(studio(1));
    assert!(follow.retry(AGENT, || "retry-1".into()).is_none());
    let place = place("held_elsewhere", STUDIO, false);
    let Shown::Stuck { second, there, .. } = row(&follow, Some(&place), &names).shown() else {
        panic!("the stop is stuck")
    };
    assert_eq!(second, "Part of the move wouldn’t undo itself.");
    assert_eq!(
        there.as_deref(),
        Some("Once it’s fixed, try again in Alfonso on Studio.")
    );
}

/// `record` as another Alfonso's, or as the receiving side's, with the
/// followed move's own id.
fn impostors(step: &str) -> [Move; 2] {
    let mut other = record(step, OFFICE, SOURCE);
    other.agent_id = "agent_0000000000000099".into();
    [other, record(step, OFFICE, "receiver")]
}

#[test]
fn a_status_of_another_alfonso_or_the_receiving_side_is_never_the_moves_even_on_a_new_link() {
    let names = ModuleNames::default();
    let before = place("held_elsewhere", STUDIO, false);
    let mut follow = from_studio("sealed", OFFICE, 1);
    assert!(follow.observe_origin(Link::New(2)));
    for impostor in impostors("published") {
        follow.status_due = true;
        follow.reads_at(AGENT, false, true, Instant::now());
        assert!(!follow.status_fits(AGENT, &impostor, Some(2)));
        assert!(!follow.read_on(AGENT, Ok(impostor), Some(2)));
        assert_eq!(
            follow.relinking(),
            Some(2),
            "the new link isn't taken by it"
        );
        assert_eq!(
            follow.record().unwrap().step,
            "sealed",
            "nothing shown of it"
        );
        assert!(
            !row(&follow, Some(&before), &names).can_stop(),
            "no Stop through it"
        );
    }
    // The move's own record over the new link is still taken.
    follow.status_due = true;
    follow.reads_at(AGENT, false, true, Instant::now());
    assert!(follow.read_on(AGENT, Ok(record("published", OFFICE, SOURCE)), Some(2)));
    assert_eq!(follow.relinking(), None);
    assert!(row(&follow, Some(&before), &names).can_stop());
}

#[test]
fn a_lost_stop_is_never_proven_by_another_alfonsos_or_the_receivers_record() {
    let mut follow = from_studio("sealed", OFFICE, 1);
    let (_, stop) = follow.stop(AGENT, false, || "stop-1".into()).unwrap();
    follow.pressed(&stop);
    follow.stopped(Err(Failure::Unanswered));
    for impostor in impostors("aborted") {
        assert!(!follow.proves_abort(AGENT, &impostor));
    }
    assert!(follow.proves_abort(AGENT, &record("aborted", OFFICE, SOURCE)));
}

#[test]
fn a_move_that_ended_while_its_stop_was_on_its_way_proves_the_stop_lost_after_it() {
    let mut follow = from_studio("sealed", OFFICE, 1);
    let (_, stop) = follow.stop(AGENT, false, || "stop-1".into()).unwrap();
    follow.pressed(&stop);
    // The ending is read while the stop's answer is still on its way.
    follow.status_due = true;
    follow.reads_at(AGENT, false, true, Instant::now());
    assert!(follow.read_on(AGENT, Ok(record("aborted", OFFICE, SOURCE)), Some(1)));
    follow.stopped(Err(Failure::Unanswered));
    assert_eq!(follow.uncertain_abort(), Some("stop-1"));
    assert!(follow.proves_abort(AGENT, &record("aborted", OFFICE, SOURCE)));
}
