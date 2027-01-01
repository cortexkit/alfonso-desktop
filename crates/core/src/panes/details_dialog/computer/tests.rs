use std::time::{Duration, Instant};

use serde_json::json;

use super::*;
use crate::wire::agent_move::start_reply;

fn this_computer() -> Here {
    Here::this()
}
const AGENT: &str = "agent_0000000000000042";
const B: &str = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";

fn sample(name: &str) -> Move {
    crate::wire::agent_move::samples::record(name)
}

fn names() -> ModuleNames {
    ModuleNames::default()
}

fn following(record: Move) -> Follow {
    Follow::showing(record)
}

#[test]
fn recorded_kept_chat_copy_shows_once_without_repeating_the_title() {
    let rows: Vec<serde_json::Value> = serde_json::from_str(include_str!(
        "../../../../../../fixtures/agent-move-v1/kept-chat-copy.json"
    ))
    .unwrap();
    for row in &rows[1..] {
        let bytes = row["reply_bytes"].as_str().unwrap().as_bytes().to_vec();
        let record = if row["case"] == "status-released-with-kept-copy" {
            wire::status_reply(Ok(bytes)).unwrap()
        } else {
            wire::moves_reply(Ok(bytes)).unwrap().remove(0)
        };
        let Shown::Done {
            title,
            banner,
            notices,
            kept_copy,
        } = shown(&following(record.clone()), None)
        else {
            panic!("done")
        };
        assert_eq!(
            kept_copy.as_deref(),
            Some("Computer A kept its own copy of the chats, because it had changed.")
        );
        assert!(!kept_copy.as_ref().unwrap().contains(&title));
        assert!(!kept_copy.as_ref().unwrap().contains(&banner));
        assert!(
            notices
                .iter()
                .all(|notice| !notice.second.contains("kept its own copy"))
        );
        let mut unfinished = record.clone();
        unfinished.step = "releasing".into();
        assert!(!matches!(
            shown(&following(unfinished), None),
            Shown::Done { .. }
        ));
        let mut receiver = record.clone();
        receiver.side = "receiver".into();
        if let Shown::Done { kept_copy, .. } = shown(&following(receiver), None) {
            assert_eq!(kept_copy, None);
        }
        let mut missing = record;
        missing.kept_chat_copy = false;
        let Shown::Done { kept_copy, .. } = shown(&following(missing), None) else {
            panic!("done")
        };
        assert_eq!(kept_copy, None);
    }
    let mut reply: serde_json::Value =
        serde_json::from_str(rows[1]["reply_bytes"].as_str().unwrap()).unwrap();
    reply["result"]
        .as_object_mut()
        .unwrap()
        .remove("kept_chat_copy");
    let decode = |reply: &serde_json::Value| {
        wire::status_reply(Ok(serde_json::to_vec(reply).unwrap())).unwrap()
    };
    assert!(!decode(&reply).kept_chat_copy);
    for unknown in [json!(null), json!(false), json!(["future form"])] {
        reply["result"]["kept_chat_copy"] = unknown;
        assert!(decode(&reply).kept_chat_copy);
    }
}

fn place(status: &str) -> Place {
    serde_json::from_value(json!({
        "agent_id": AGENT, "status": status, "holder_name": "Computer B",
        "holder_box": B, "archive_id": null, "archived_on": null,
        "archived_on_name": null, "stale": false, "moving": null,
    }))
    .unwrap()
}

fn shown(follow: &Follow, place: Option<&Place>) -> Shown {
    shown_while(follow, place, false)
}

/// What the row shows, also while the computer the move goes to isn't
/// connected (`away`).
fn shown_while(follow: &Follow, place: Option<&Place>, away: bool) -> Shown {
    Row {
        name: "Clio",
        here: this_computer(),
        this_name: Some("Computer A"),
        computers: Default::default(),
        this_member: None,
        place,
        follow,
        away,
        names: &names(),
    }
    .shown()
}

fn marks(shown: &Shown) -> Vec<Mark> {
    match shown {
        Shown::Moving { steps, .. } => steps.iter().map(|step| step.mark).collect(),
        other => panic!("not moving: {other:?}"),
    }
}

#[test]
fn a_source_run_walks_the_five_lines_in_order() {
    use Mark::*;
    let held_elsewhere = place("held_elsewhere");
    for (case, handed, expected) in [
        (
            "status-preparing",
            false,
            [Running, NotStarted, NotStarted, NotStarted, NotStarted],
        ),
        (
            "status-preparing-held",
            false,
            [Waiting, NotStarted, NotStarted, NotStarted, NotStarted],
        ),
        (
            "status-exported",
            false,
            [Running, NotStarted, NotStarted, NotStarted, NotStarted],
        ),
        (
            "status-sealed",
            false,
            [Done, Running, NotStarted, NotStarted, NotStarted],
        ),
        (
            "status-published",
            false,
            [Done, Done, Running, NotStarted, NotStarted],
        ),
        // The other computer holds it before the step changes here.
        (
            "status-published",
            true,
            [Done, Done, Done, Running, NotStarted],
        ),
        ("status-releasing", true, [Done, Done, Done, Done, Running]),
    ] {
        let follow = following(sample(case));
        let place = handed.then_some(&held_elsewhere);
        assert_eq!(marks(&shown(&follow, place)), expected, "{case}");
    }
    let Shown::Moving { steps, title, .. } = shown(&following(sample("status-published")), None)
    else {
        unreachable!()
    };
    assert_eq!(title, "Moving to Computer B");
    let words: Vec<&str> = steps.iter().map(|step| step.words.as_str()).collect();
    assert_eq!(
        words,
        [
            "Pausing Clio and gathering what moves",
            "Sealing it for the trip",
            "Waiting for Computer B to take it",
            "Handing Clio over to Computer B",
            "Clearing its copy on this computer",
        ]
    );
}

#[test]
fn a_held_step_waits_with_its_reason() {
    let Shown::Moving { steps, action, .. } =
        shown(&following(sample("status-preparing-held")), None)
    else {
        unreachable!()
    };
    assert_eq!(
        steps[0].note.as_deref(),
        Some("Waiting for Runner to get ready. Trying again…")
    );
    assert_eq!(steps[0].mark, Mark::Waiting);
    assert_eq!(steps[0].tone, Tone::Waiting);
    assert_eq!(action, Some(Action::Stop), "a held step can still stop");
}

#[test]
fn a_retry_names_only_the_participant_currently_waiting() {
    let mut record = sample("status-lease-acquiring");
    for (id, expected) in [("prefrontal", "Agent Coordination"), ("runner", "Runner")] {
        record.hold.as_mut().unwrap().module_id = Some(id.into());
        let Shown::Moving { steps, alert, .. } = shown(&following(record.clone()), None) else {
            panic!("a retry is not a stopped move");
        };
        assert!(alert.is_none());
        let note = format!("Waiting for {expected} to get ready. Trying again…");
        assert_eq!(steps[0].note.as_deref(), Some(note.as_str()));
        assert!(steps[0].spoken().ends_with(&note));
    }
}

#[test]
fn stop_is_offered_until_the_other_computer_starts_taking_it_over() {
    let held_elsewhere = place("held_elsewhere");
    for (case, handed, offered) in [
        ("status-preparing", false, true),
        ("status-preparing-held", false, true),
        ("status-exported", false, true),
        ("status-sealed", false, true),
        ("status-published", false, true),
        ("status-published", true, false),
        ("status-releasing", false, false),
        ("status-releasing", true, false),
        ("status-released-unenforced", true, false),
        ("abort-accepted", false, false),
        ("status-abort-stuck", false, false),
        ("status-contract-violation", false, false),
    ] {
        let record = sample(case);
        assert_eq!(
            stoppable(&record, handed),
            offered,
            "{case}, handed {handed}"
        );
        let follow = following(record);
        assert_eq!(
            follow.stop(AGENT, handed, || "key".into()).is_some(),
            offered,
            "{case}, handed {handed}"
        );
        let place = handed.then_some(&held_elsewhere);
        if let Shown::Moving { action, .. } = shown(&follow, place) {
            assert_eq!(
                action == Some(Action::Stop),
                offered,
                "{case}, handed {handed}"
            );
        }
    }
    let Shown::Moving { action, .. } = shown(&following(sample("status-releasing")), None) else {
        unreachable!()
    };
    assert_eq!(
        action,
        Some(Action::Late(
            "It can’t be stopped now: Computer B has started taking it over. It finishes on \
             Computer B."
                .into()
        ))
    );
}

#[test]
fn a_stop_refused_as_too_late_shows_the_sentence_and_reads_the_move_again() {
    let mut follow = following(sample("status-published"));
    let (_, req) = follow.stop(AGENT, false, || "stop-1".into()).unwrap();
    follow.pressed(&req);
    let refused = crate::wire::agent_move::abort_reply(crate::wire::agent_move::samples::answer(
        &crate::wire::agent_move::samples::case("abort-after-boundary"),
    ));
    follow.stopped(refused);
    assert!(follow.presses.not_stoppable);
    assert!(follow.reads_due(false), "the move is read again");
    assert!(follow.stop(AGENT, false, || "stop-2".into()).is_none());
    assert!(matches!(
        shown(&follow, None),
        Shown::Moving {
            action: Some(Action::Late(_)),
            ..
        }
    ));
}

#[test]
fn try_again_is_offered_only_while_stopping_is_stuck() {
    let stuck = following(sample("status-abort-stuck"));
    let Shown::Stuck {
        first,
        second,
        there,
        ..
    } = shown(&stuck, None)
    else {
        panic!("stuck")
    };
    assert_eq!(there, None, "the button stands there");
    assert_eq!(
        first,
        "Stopping the move is stuck, so Clio stays paused on this computer."
    );
    assert_eq!(
        second,
        "Runner wouldn’t undo its part. Once it’s fixed, try again."
    );
    let (operation, req) = stuck.retry(AGENT, || "retry-1".into()).unwrap();
    assert_eq!(operation.kind, "agent.move_abort");
    assert_eq!(
        req.params(),
        &json!({"cut_id": "00000000000000000000000000000003", "request_key": "retry-1"})
    );
    for case in [
        "status-preparing",
        "status-published",
        "status-releasing",
        "abort-accepted",
        "status-held-as-fork",
        "status-contract-violation",
        "status-aborted",
    ] {
        let follow = following(sample(case));
        assert!(follow.retry(AGENT, || "k".into()).is_none(), "{case}");
        assert!(
            !matches!(shown(&follow, None), Shown::Stuck { .. }),
            "{case}"
        );
    }
}

#[test]
fn other_holds_show_as_a_step_that_didnt_finish_with_their_reason() {
    let Shown::Moving {
        alert,
        steps,
        action,
        ..
    } = shown(&following(sample("status-contract-violation")), None)
    else {
        panic!("moving")
    };
    assert_eq!(
        alert.as_deref(),
        Some("The move is stuck: Runner answered in a way it shouldn’t, so it waits for a repair.")
    );
    assert_eq!(steps[0].mark, Mark::Failed);
    assert_eq!(action, None);
}

#[test]
fn each_ending_reads_as_drawn() {
    let Shown::Done {
        title,
        banner,
        notices,
        ..
    } = shown(&following(sample("status-released-unenforced")), None)
    else {
        panic!("done")
    };
    assert_eq!(title, "Moved to Computer B");
    assert_eq!(banner, "Clio now lives on Computer B.");
    // A module that couldn't lock the old copy is for whoever runs the
    // modules: the person reaches the Fonso wherever it lives, so the
    // finished move tells them nothing about it.
    assert_eq!(notices, []);

    let Shown::Done { notices, .. } =
        shown(&following(sample("status-released-with-losses")), None)
    else {
        panic!("done")
    };
    assert_eq!(notices[0].first, "Moved with losses");
    assert_eq!(
        notices[0].second,
        "Computer B doesn’t run Optional, so Optional’s part of Clio stayed on this computer. It \
         goes with Clio if it comes back here, or once Computer B runs Optional."
    );

    assert_eq!(
        shown(&following(sample("status-aborted")), None),
        Shown::Stopped {
            title: "The move stopped".into(),
            first: "Clio stays on this computer and works as before.".into(),
            second: "You stopped the move before Computer B took it over.".into(),
        }
    );
    assert!(matches!(
        shown(&following(sample("abort-accepted")), None),
        Shown::Moving {
            action: Some(Action::Stopping),
            ..
        }
    ));
}

#[test]
fn a_stopped_move_names_the_service_and_distinguishes_changed_from_unverified_data() {
    use crate::wire::agent_move::samples::{answer, case};
    let message = "This computer has a separate copy of the reminder.";
    for (state, reason, expected) in [
        (
            "advanced",
            Some(message),
            "Automations has newer data for Clio on Computer B.",
        ),
        (
            "advanced",
            None,
            "Automations has newer data for Clio on Computer B.",
        ),
        (
            "unknown",
            None,
            "Automations couldn’t verify Clio’s data on Computer B.",
        ),
    ] {
        let mut reply: serde_json::Value =
            serde_json::from_slice(&answer(&case("status-aborted")).unwrap()).unwrap();
        let row = &mut reply["result"];
        row["reason"] = json!("diverged");
        row["detail"] = json!({"module_id": "basal", "state": state, "ref": AGENT});
        if let Some(reason) = reason {
            row["detail"]["reason"] = json!(reason);
        }
        let follow =
            following(wire::status_reply(Ok(serde_json::to_vec(&reply).unwrap())).unwrap());
        let Shown::Stopped { first, second, .. } = shown(&follow, None) else {
            panic!("expected a stopped move")
        };
        assert_eq!(second, expected);
        assert_eq!(first, "Clio stays on this computer.");
        assert_eq!(follow.refusal_message(), reason);
    }
}

#[test]
fn each_refused_start_has_a_plain_line() {
    let expected = [
        (
            "unknown-member",
            "Computer B isn’t one of your computers any more.",
        ),
        ("target-is-this-computer", "The move couldn’t start."),
        (
            "not-holder",
            "Clio doesn’t live on this computer any more, so it can’t move from here.",
        ),
        (
            "liveness-unknown",
            "Clio is busy, so it can’t move now: this computer can’t tell yet whether its chats \
             are idle. Try again once it’s idle.",
        ),
        (
            "session-active",
            "Clio is busy, so it can’t move now: one of its chats is still open. Try again \
             once it’s idle.",
        ),
        (
            "participant-run-active",
            "Clio is busy, so it can’t move now: its chat is writing a reply. Try again once \
             it’s idle.",
        ),
        (
            "participant-custom-busy",
            "Clio is busy, so it can’t move now: Runner is still working for it. Try again \
             once it’s idle.",
        ),
        (
            "participant-unavailable",
            "Runner isn’t ready, so Clio can’t move yet.",
        ),
        (
            "operator-declined",
            "Verifying it’s you didn’t complete, so Clio didn’t move.",
        ),
        (
            "operator-presence-unavailable",
            "This computer couldn’t ask you to verify it’s you, so Clio didn’t move.",
        ),
        (
            "busy-after-confirmation",
            "Clio is busy, so it can’t move now: Runner is still working for it. Try again \
             once it’s idle.",
        ),
        (
            "move-cap",
            "This computer is already moving four Fonsos. Try again once one of them has moved.",
        ),
        (
            "hub-not-ready",
            "Your computers aren’t connected to each other yet. Try again in a moment.",
        ),
        (
            "move-in-progress",
            "Clio is already moving to another computer.",
        ),
        (
            "phone-move-declined",
            "Verifying it’s you didn’t complete, so Clio didn’t move.",
        ),
        (
            "project-folder-missing",
            "Computer B has no folder for the project Field notes yet. Choose one there first: \
             open Alfonso on Computer B, then Projects & Workspaces.",
        ),
        (
            "workspace-folder-missing",
            "Computer B has no folder for the workspace Field work yet. Choose one there first: \
             open Alfonso on Computer B, then Projects & Workspaces.",
        ),
    ];
    let admission: Vec<String> = crate::wire::agent_move::samples::cases()
        .iter()
        .filter(|case| {
            case["outcome"] == "error"
                && crate::wire::agent_move::samples::request(case)["method"] == "agent.move"
        })
        .map(|case| case["case"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(
        admission.len(),
        expected.len(),
        "every refused start is worded"
    );
    for (name, words) in expected {
        let case = crate::wire::agent_move::samples::case(name);
        let failure = start_reply(crate::wire::agent_move::samples::answer(&case)).unwrap_err();
        assert_eq!(
            start_refusal(&failure, "Clio", "Computer B", this_computer(), &names()),
            words,
            "{name}"
        );
    }
    assert_eq!(
        start_refusal(
            &Failure::Unanswered,
            "Clio",
            "Computer B",
            this_computer(),
            &names()
        ),
        super::super::UNANSWERED
    );
}

fn targets() -> Targets {
    serde_json::from_value(json!({"agent_id": AGENT, "targets": [
        {"box": "a".repeat(32), "can_take": true, "name": "Computer A", "reasons": [], "record_written_at": 700},
        {"box": B, "can_take": true, "name": "Computer B", "reasons": [], "record_written_at": 700},
        {"box": "c".repeat(32), "can_take": false, "name": null, "reasons": [
            {"kind": "different_runner", "module": "voice"},
            {"kind": "version_pair_untested", "module": "magic-context", "ref_kind": "agent", "writes": "v2", "reads": null},
        ], "record_written_at": 700},
        {"box": "d".repeat(32), "can_take": false, "name": "Studio", "reasons": [
            {"kind": "different_runner", "module": "voice"},
        ], "record_written_at": 700},
    ]}))
    .unwrap()
}

#[test]
fn the_tiles_are_every_other_computer_greyed_where_it_cant_read_the_alfonso() {
    let a = "a".repeat(32);
    let tiles = tiles(
        &targets(),
        Some(a.as_str()),
        Some("Computer A"),
        &Default::default(),
        &names(),
    );
    let shown: Vec<(&str, &str, bool)> = tiles
        .iter()
        .map(|tile| (tile.name.as_str(), tile.line.as_str(), tile.enabled))
        .collect();
    assert_eq!(
        shown,
        [
            ("Computer B", "Paired · can take it", true),
            (
                "A computer with no name",
                "Can’t read its memory yet",
                false
            ),
            ("Studio", "Doesn’t run Voice", false),
        ]
    );
    assert_eq!(tiles[0].member, B);
    // Until this computer's member id is known, its name leaves it out.
    let by_name = super::tiles(
        &targets(),
        None,
        Some("Computer A"),
        &Default::default(),
        &names(),
    );
    assert_eq!(by_name.len(), 3);
    assert!(by_name.iter().all(|tile| tile.name != "Computer A"));
}

/// A computer that isn't connected can be picked, and what that means is said
/// before the press. The line keeps its room once it was there. A computer that
/// can't take the Alfonso keeps its own reason.
#[test]
fn a_picked_computer_that_isnt_connected_says_so_before_the_press() {
    let listed = |away: bool| {
        let a = "a".repeat(32);
        let mut tiles = tiles(
            &targets(),
            Some(a.as_str()),
            None,
            &Default::default(),
            &names(),
        );
        for tile in tiles.iter_mut().filter(|_| away) {
            tile.isnt_connected(
                "Not connected".into(),
                Some("Last heard from 3 h ago".into()),
            );
        }
        tiles
    };
    let words = "Computer B isn’t connected. Until it is, Clio can’t answer. You can stop the \
                 move at any time.";
    let mut picker = Picker::default();
    let here = listed(false);
    picker.note_away(&here);
    assert_eq!(picker.away_line("Clio", &here), None);
    assert!(!picker.has_heard_line(&here));
    let gone = listed(true);
    let lines: Vec<&str> = gone.iter().map(|tile| tile.line.as_str()).collect();
    assert_eq!(
        lines,
        [
            "Not connected",
            "Can’t read its memory yet",
            "Doesn’t run Voice"
        ]
    );
    assert!(gone[0].enabled && picker.can_start(&gone));
    assert_eq!(
        gone[0].spoken(&gone[0].name),
        "Computer B, Not connected, Last heard from 3 h ago"
    );
    assert!(gone[1].heard.is_none() && picker.has_heard_line(&gone));
    assert_eq!(
        picker.away_line("Clio", &gone),
        Some((words.to_owned(), true))
    );
    picker.note_away(&gone);
    assert_eq!(
        picker.away_line("Clio", &here),
        Some((words.to_owned(), false)),
        "its room stays"
    );
    assert!(picker.has_heard_line(&here));
}

/// A computer that doesn't run a service the Alfonso uses can still take it,
/// and what that means is said before the press, in Entorhinal's own recorded
/// answer. The line keeps its room for a tile that has nothing to say.
#[test]
fn a_service_that_doesnt_run_on_the_picked_computer_is_named_before_the_press() {
    use crate::wire::agent_move::samples::{answer, recorded_targets};
    let targets = crate::wire::agent_move::targets_reply(answer(&recorded_targets(
        "live-target-missing-modules",
    )))
    .unwrap();
    let a = "a".repeat(32);
    let tiles = tiles(
        &targets,
        Some(a.as_str()),
        None,
        &Default::default(),
        &names(),
    );
    let lines: Vec<(&str, bool)> = tiles
        .iter()
        .map(|tile| (tile.line.as_str(), tile.enabled))
        .collect();
    assert_eq!(
        lines,
        [
            (CAN_TAKE, true),
            ("Can’t read its Runner data yet", false),
            (CAN_TAKE, true)
        ]
    );
    let words = "A computer with no name doesn’t run Optional and Runner. What those services \
                 keep for Clio waits there until they do.";
    let mut picker = Picker::default();
    assert_eq!(
        picker.waits_line("Clio", &tiles),
        Some((words.to_owned(), false)),
        "Computer B runs them all"
    );
    assert!(picker.pick(&tiles, 2));
    assert_eq!(
        picker.waits_line("Clio", &tiles),
        Some((words.to_owned(), true))
    );
    let mut one = tiles.clone();
    one[2].waits_for.truncate(1);
    assert_eq!(
        picker.waits_line("Clio", &one).unwrap().0,
        "A computer with no name doesn’t run Optional. What that service keeps for Clio waits \
         there until it does."
    );
    for tile in &mut one {
        tile.waits_for.clear();
    }
    assert_eq!(picker.waits_line("Clio", &one), None);
}

/// A move that waits for a computer that isn't connected says so at once, with
/// or without Entorhinal's own word that it can't reach it, and no longer once
/// the computer is there, the move was stopped or it is at another step.
#[test]
fn a_move_that_waits_for_a_computer_that_isnt_connected_says_so_at_once() {
    let step = |shown: &Shown, at: usize| match shown {
        Shown::Moving { steps, .. } => steps[at].clone(),
        other => panic!("not moving: {other:?}"),
    };
    let mut held = sample("status-published");
    held.hold = Some(Hold {
        code: "door_unavailable".into(),
        module_id: None,
    });
    for record in [sample("status-published"), held.clone()] {
        let follow = following(record);
        let waits = step(&shown_while(&follow, None, true), 2);
        assert_eq!(waits.words, "Waiting for Computer B");
        assert_eq!((waits.mark, waits.tone), (Mark::Waiting, Tone::Waiting));
        assert_eq!(
            waits.note.as_deref(),
            Some("It isn’t connected, and Clio can’t answer until it is.")
        );
        let there = step(&shown(&follow, None), 2);
        assert_eq!(there.words, "Waiting for Computer B to take it");
    }
    let mut asked = held.clone();
    asked.hold.as_mut().unwrap().module_id = Some("prefrontal".into());
    let mut stopping = held;
    stopping.abort_requested = Some(wire::AbortRequested {
        reason: Some("operator".into()),
    });
    for record in [asked, stopping, sample("status-sealed")] {
        let at = if record.step == "sealed" { 1 } else { 2 };
        let follow = following(record);
        let away = step(&shown_while(&follow, None, true), at);
        assert_eq!(away, step(&shown(&follow, None), at));
    }
    let place = place("held_elsewhere");
    let follow = following(sample("status-published"));
    assert_eq!(
        shown_while(&follow, Some(&place), true),
        shown(&follow, Some(&place)),
        "the computer holds it already"
    );
}

/// The other computer's own reason is said here, and a reason this app
/// doesn't know is never told as a computer that can't be reached.
#[test]
fn a_move_held_on_the_other_computer_says_that_computers_reason() {
    let note = |code: &str, module: Option<&str>| {
        let mut record = sample("status-published");
        record.hold = Some(Hold {
            code: code.into(),
            module_id: module.map(Into::into),
        });
        match shown(&following(record), None) {
            Shown::Moving { steps, .. } => steps[2].note.clone().unwrap(),
            other => panic!("not moving: {other:?}"),
        }
    };
    for module in [None, Some("entorhinal")] {
        assert_eq!(
            note("receiver_disk_full", module),
            "Computer B doesn’t have enough free disk space. The move goes on once there is room."
        );
    }
    assert_eq!(note("door_unavailable", None), "Can’t reach it");
    assert_eq!(note("a_later_reason", None), WAITING);
}

#[test]
fn this_computer_is_the_holder_every_confirmed_place_here_names() {
    let here = place("held_here");
    let mut other = place("held_here");
    assert_eq!(this_member([&here, &place("held_elsewhere")]), Some(B));
    other.holder_box = Some("e".repeat(32));
    assert_eq!(this_member([&here, &other]), None, "they disagree");
    let mut stale = place("held_here");
    stale.stale = true;
    assert_eq!(this_member([&stale]), None);
}

#[test]
fn the_picker_steps_over_greyed_tiles_and_sentence_asks_to_verify_its_you() {
    let a = "a".repeat(32);
    let tiles = tiles(
        &targets(),
        Some(a.as_str()),
        None,
        &Default::default(),
        &names(),
    );
    let mut picker = Picker::default();
    assert_eq!(picker.picked(&tiles).map(|(at, _)| at), Some(0));
    assert_eq!(picker.step(&tiles, 1), None, "the others are greyed");
    assert!(!picker.pick(&tiles, 1), "a greyed tile can't be picked");
    assert_eq!(picker.button(&tiles), "Move to Computer B");
    assert_eq!(
        sentence("Clio", "Computer B"),
        "Clio stops here and continues on Computer B. Its chats, memory, notes and settings \
         move with it, and it lives on Computer B from then on. It moves only while it’s idle. \
         You’ll be asked to verify it’s you."
    );
}

#[test]
fn a_start_tried_again_keeps_its_request_key_until_one_is_accepted() {
    let a = "a".repeat(32);
    let tiles = tiles(
        &targets(),
        Some(a.as_str()),
        None,
        &Default::default(),
        &names(),
    );
    let mut follow = Follow::default();
    let mut picker = Picker::default();
    let (operation, first) = picker
        .request(&follow, AGENT, &tiles, || "key-1".into())
        .unwrap();
    assert_eq!(operation.kind, "agent.move");
    assert_eq!(
        first.params(),
        &json!({"agent_id": AGENT, "to": B, "request_key": "key-1"})
    );
    picker.start(&mut follow, &first, "Computer B");
    assert!(
        picker
            .request(&follow, AGENT, &tiles, || "x".into())
            .is_none(),
        "one at a time"
    );
    // No answer: the next press sends the same move under the same key.
    assert!(!follow.started(Some(&mut picker), Err(Failure::Unanswered)));
    assert_eq!(
        picker.note("Clio", this_computer(), &names()).as_deref(),
        Some(super::super::UNANSWERED)
    );
    let (_, again) = picker
        .request(&follow, AGENT, &tiles, || panic!("a new key"))
        .unwrap();
    assert_eq!(again, first);
    // A refusal keeps it too: nothing was written.
    picker.start(&mut follow, &again, "Computer B");
    let busy = start_reply(crate::wire::agent_move::samples::answer(
        &crate::wire::agent_move::samples::case("session-active"),
    ));
    follow.started(Some(&mut picker), busy);
    let (_, third) = picker
        .request(&follow, AGENT, &tiles, || panic!("a new key"))
        .unwrap();
    assert_eq!(third, first);
    // Accepted: the dialog follows the move, and a later start is another.
    picker.start(&mut follow, &third, "Computer B");
    let accepted = start_reply(crate::wire::agent_move::samples::answer(
        &crate::wire::agent_move::samples::case("move-accepted"),
    ));
    assert!(follow.started(Some(&mut picker), accepted));
    assert!(follow.following());
    assert!(follow.reads_due(false), "the move is read at once");
    let (_, next) = Picker::default()
        .request(&follow, AGENT, &tiles, || "key-2".into())
        .unwrap();
    assert_eq!(next.params()["request_key"], "key-2");
}

#[test]
fn a_stop_tried_again_keeps_its_request_key_until_one_is_accepted() {
    let mut follow = following(sample("status-published"));
    let (_, first) = follow.stop(AGENT, false, || "stop-1".into()).unwrap();
    follow.pressed(&first);
    assert!(
        follow.stop(AGENT, false, || "x".into()).is_none(),
        "one at a time"
    );
    follow.stopped(Err(Failure::Unanswered));
    assert_eq!(
        follow
            .presses
            .failure
            .as_ref()
            .map(|f| stop_refusal(f, "Clio", this_computer())),
        Some(super::super::UNANSWERED.into())
    );
    let (_, again) = follow.stop(AGENT, false, || panic!("a new key")).unwrap();
    assert_eq!(again, first);
    follow.pressed(&again);
    let mut accepted = sample("abort-accepted");
    accepted.cut_id = "00000000000000000000000000000001".into();
    follow.stopped(Ok(accepted));
    // Stuck afterwards: Try again is a new request.
    let mut stuck = sample("status-abort-stuck");
    stuck.cut_id = "00000000000000000000000000000001".into();
    assert!(follow.read(Ok(stuck)));
    let (_, retry) = follow.retry(AGENT, || "retry-1".into()).unwrap();
    assert_eq!(retry.params()["request_key"], "retry-1");
}

#[test]
fn a_notice_reads_the_move_again_and_quiet_falls_back_to_reading_every_two_seconds() {
    let start = Instant::now();
    let mut follow = following(sample("status-preparing"));
    follow.observe(None, 0, start);
    assert!(!follow.reads_due(false), "nothing new on opening");
    follow.observe(None, 1, start + Duration::from_secs(1));
    assert_eq!(
        follow.reads(AGENT, false, start + Duration::from_secs(1)),
        [crate::wire::agent_move::status(
            AGENT,
            "00000000000000000000000000000001"
        )]
    );
    follow.read(Ok(sample("status-exported")));
    // Nine seconds after the notice, still nothing.
    follow.observe(None, 1, start + Duration::from_secs(10));
    assert!(!follow.reads_due(false));
    assert_eq!(
        follow.next_poll(start + Duration::from_secs(10)),
        Some(Duration::from_secs(1))
    );
    follow.observe(None, 1, start + Duration::from_secs(11));
    assert!(follow.reads_due(false));
    follow.reads(AGENT, false, start + Duration::from_secs(11));
    follow.read(Ok(sample("status-sealed")));
    follow.observe(None, 1, start + Duration::from_secs(12));
    assert!(!follow.reads_due(false), "two seconds between reads");
    assert_eq!(
        follow.next_poll(start + Duration::from_secs(12)),
        Some(Duration::from_secs(1))
    );
    // An ended move is no longer read.
    let mut done = sample("status-released-unenforced");
    done.cut_id = "00000000000000000000000000000001".into();
    follow.reads(AGENT, false, start + Duration::from_secs(13));
    follow.observe(None, 1, start + Duration::from_secs(13));
    follow.reads(AGENT, false, start + Duration::from_secs(13));
    follow.read(Ok(done));
    assert_eq!(follow.next_poll(start + Duration::from_secs(13)), None);
    follow.observe(None, 1, start + Duration::from_secs(60));
    assert!(!follow.reads_due(false));
}

#[test]
fn the_list_of_computers_reads_once_and_says_why_it_couldnt() {
    let mut follow = Follow::default();
    assert!(follow.reads_due(true));
    assert_eq!(
        follow.reads(AGENT, true, Instant::now()),
        [crate::wire::agent_move::targets(AGENT)]
    );
    assert_eq!(
        listing_notice(follow.listing(), "Clio"),
        Some((READING.into(), false))
    );
    follow.listed(Err(Failure::Refused {
        code: "claim_unavailable".into(),
        detail: None,
    }));
    assert_eq!(
        listing_notice(follow.listing(), "Clio"),
        Some((
            "Where Clio lives isn’t confirmed yet. Try again in a moment.".into(),
            true
        ))
    );
    assert!(follow.read_list_again());
    follow.reads(AGENT, true, Instant::now());
    follow.listed(Err(Failure::Unanswered));
    assert_eq!(
        listing_notice(follow.listing(), "Clio"),
        Some((UNREAD.into(), true))
    );
    follow.listed(Err(Failure::Refused {
        code: "held_elsewhere".into(),
        detail: Some(json!({"holder": B, "holder_name": "Computer B", "epoch": 2})),
    }));
    assert!(follow.held_elsewhere());
    // Connected Devices names it where the refusal doesn't, by its member id.
    let mut unnamed = Follow::default();
    unnamed.listed(Err(Failure::Refused {
        code: "held_elsewhere".into(),
        detail: Some(json!({"holder": B, "holder_name": null, "epoch": 2})),
    }));
    let modules = names();
    let row = |computers| Row {
        name: "Clio",
        here: this_computer(),
        this_name: Some("Computer A"),
        computers,
        this_member: None,
        place: None,
        follow: &unnamed,
        away: false,
        names: &modules,
    };
    const KEY: &str = "cccccccccccccccccccccccccccccccc";
    let birch = crate::computer_labels::Known {
        id: KEY,
        name: Some("Birch"),
        live: true,
    };
    let known = crate::computer_labels::Names::new(None, [birch]).with_machines([(B, KEY)]);
    let by_devices = crate::computer_labels::Machines::new(&known, []);
    for (computers, title) in [(by_devices, "Birch"), (Default::default(), NO_NAME)] {
        assert!(matches!(
            row(computers).shown(),
            Shown::Rest { title: said, movable: false, .. } if said == title
        ));
    }
    assert_eq!(
        shown(&follow, None),
        Shown::Rest {
            title: "Computer B".into(),
            line: None,
            movable: false,
        }
    );
    assert_eq!(
        shown(&Follow::default(), Some(&place("held_here"))),
        Shown::Rest {
            title: "Computer A".into(),
            line: Some("This computer".into()),
            movable: true,
        }
    );
}

#[test]
fn the_rail_names_the_computer_it_moves_to() {
    let mut leaving = place("held_here");
    leaving.moving = Some(crate::model::Moving {
        peer: None,
        side: "source".into(),
        peer_name: Some("Test VM".into()),
    });
    assert_eq!(
        rail_line(Some(&leaving)).as_deref(),
        Some("Moving to Test VM")
    );
    let mut coming = leaving.clone();
    coming.moving.as_mut().unwrap().side = "receiver".into();
    assert_eq!(rail_line(Some(&coming)), None);
    assert_eq!(rail_line(Some(&place("held_here"))), None);
}
