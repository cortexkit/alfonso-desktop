//! A move of an Alfonso held on a paired computer, through recording links
//! for the workshop that holds it, the shed and this computer. The choice is
//! read from the workshop and leaves it out, never this computer; the start
//! goes to the workshop once, through the input gate; the move is then
//! followed there, Stop included, whoever holds the Alfonso next. A move
//! this computer started stays this computer's on both sides of the
//! handover. A late frame, a new link, a lost answer or a computer paired
//! again never sends a change a second time. A start or a stop whose answer
//! was lost keeps its conflict key until a read from the computer it went
//! to shows how it went: that start's own record, or a status that shows
//! the stop; that start is kept, and followed there, across the details
//! closing and opening again.

use alfonso_core::panes::details_dialog::computer as rules;
use rune::{Key, KeyEvent, Mods};

use super::*;

const CUT: &str = "22222222222222222222222222222222";
/// This computer's member id, as its places and the workshop's list name it.
const HERE_BOX: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";
const MOVE: &str = "details-computer-move";
const START: &str = "details-computer-start";
const STOP: &str = "details-computer-stop";
const TRY_AGAIN: &str = "details-computer-try-again";

/// A reply as Fonsos and Projects wraps it.
fn result(value: Value) -> Vec<u8> {
    bytes(&json!({ "result": value }))
}

/// The move of `agent` leaving the computer that lists it, at `step`, to
/// the computer `peer` called `name`, as the recorded status reads it.
fn record(agent: &str, step: &str, (peer, name): (&str, &str)) -> Value {
    json!({
        "abort_requested": null, "activated_at_ms": null, "agent_id": agent,
        "attempts": 0, "created_at_ms": 700, "cut_accept": null, "cut_id": CUT,
        "detail": null, "hold": null, "peer": peer, "peer_name": name, "reason": null,
        "record_version": 0, "request_key": "move", "seal_sent": false,
        "side": "source", "step": step, "updated_at_ms": 700,
    })
}

const DESK: (&str, &str) = (HERE_BOX, "Desk");
const TO_SHED: (&str, &str) = (SHED_BOX, "Shed");

/// The workshop's list of computers for `agent`: this one, itself and the
/// shed, which can each take it, and one that can't yet.
fn targets(agent: &str) -> Vec<u8> {
    result(
        json!({"agent_id": agent, "protection": "account_keys", "targets": [
            {"box": HERE_BOX, "can_take": true, "name": "Desk", "reasons": []},
            {"box": WORKSHOP_BOX, "can_take": true, "name": "Workshop", "reasons": []},
            {"box": SHED_BOX, "can_take": true, "name": "Shed", "reasons": []},
            {"box": "c".repeat(32), "can_take": false, "name": "Laptop", "reasons": [
                {"kind": "version_pair_untested", "module": "magic-context", "ref_kind": "agent",
                 "writes": "v3", "reads": ["v2"]},
            ]},
        ]}),
    )
}

/// A computer that shares every details operation, answering a move of
/// `agent` to `to` that runs at `step`.
fn mover(agent: &str, step: &str, to: (&str, &str)) -> Arc<Recorder> {
    let recorder = computer(&[agent]);
    answer_moves(&recorder, agent, step, to);
    recorder.offer(DETAILS_OFFERS);
    recorder
}

fn answer_moves(recorder: &Recorder, agent: &str, step: &str, to: (&str, &str)) {
    let mut stopped = record(agent, step, to);
    stopped["abort_requested"] = json!({"detail": null, "reason": "operator"});
    recorder
        .reply("agent.archive_targets", targets(agent))
        .reply("agent.moves", result(json!({"moves": []})))
        .reply(
            "agent.move",
            result(json!({"cut_id": CUT, "step": "preparing"})),
        )
        .reply("agent.move_status", result(record(agent, step, to)))
        .reply("agent.move_abort", result(stopped));
}

/// The window with its focused Alfonso held on `workshop`, the shed paired
/// too, approvals ready for the workshop, and the details open once the
/// workshop's offers have arrived. Every outcome reaches the dialog.
fn held_on(workshop: &Arc<Recorder>, shed: &Arc<Recorder>) -> Paired {
    let configuration = json_of(include_str!(
        "../../../../fixtures/agent-configuration-v1.5/samples.json"
    ))["fresh"]["reply"]
        .clone();
    workshop.reply("agent.configuration", bytes(&configuration));
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(workshop)),
        (SHED, SHED_BOX, Some(shed)),
    ];
    let mut w = window_with(|s, agent| {
        place_elsewhere(s, agent, &computers, (WORKSHOP_BOX, "Workshop"));
        in_project(s, agent);
        s.data.approval_keys.scene(WORKSHOP, ready());
        s.data.approval_keys.scene(SHED, ready());
    });
    settled(&mut w);
    open_in(&mut w, None);
    w.until("the workshop's offers", |rt| offered(rt, 1));
    // A fresh opening asks the holder for its own list of moves.
    let held = Arc::clone(workshop);
    w.until("the workshop's list of moves", move |_| {
        held.answered("agent.moves") >= 1
    });
    w.idle();
    w
}

fn settled(w: &mut Paired) {
    w.rt.update(|s, _| {
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
}

fn shows(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|node| !node.exiting && node.key.as_deref() == Some(key))
}

/// Whether the choice shows a computer called `name`.
fn tile_named(rt: &Runtime<App>, name: &str) -> bool {
    rt.elements().iter().any(|node| {
        !node.exiting
            && node
                .key
                .as_deref()
                .is_some_and(|key| key.starts_with("details-computer-tile-"))
            && node
                .label
                .as_deref()
                .is_some_and(|label| label.starts_with(name))
    })
}

/// Focuses the control keyed `key` and presses Return on it, as the
/// keyboard does: a control that can't act takes no focus and no press.
fn press_on(w: &mut Paired, key: &str) {
    let key = key.to_owned();
    w.rt.update(move |_, tx| tx.focus(key, true));
    crate::screen_tests::settle(&mut w.rt, 2);
    w.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    crate::screen_tests::settle(&mut w.rt, 2);
}

/// What `recorder` was asked of `method`: each one's parameters, and
/// whether it was a change.
fn asked(recorder: &Recorder, method: &str) -> Vec<(Value, bool)> {
    recorder
        .asked()
        .into_iter()
        .filter(|asked| asked.method == method && !asked.watch)
        .map(|asked| (asked.params, asked.write))
        .collect()
}

fn count(recorder: &Recorder, method: &str) -> usize {
    asked(recorder, method).len()
}

/// The move operations a recorder was asked, of any kind.
fn moves_asked(recorder: &Recorder) -> usize {
    [
        "agent.move",
        "agent.move_abort",
        "agent.move_status",
        "agent.moves",
        "agent.archive_targets",
    ]
    .iter()
    .map(|method| count(recorder, method))
    .sum()
}

/// Opens the workshop's choice of computers, picks `tile` and starts the
/// move there: the one change the press makes. With `hold`, the workshop
/// holds every answer from the press on.
fn start_to(w: &mut Paired, workshop: &Arc<Recorder>, tile: &str, hold: bool) {
    assert!(shows(&w.rt, MOVE), "Move\u{2026} is drawn");
    assert!(drawn(&w.rt, rules::MOVE_THERE));
    press_on(w, MOVE);
    w.until("the workshop's list of computers", |rt| {
        tile_named(rt, "Desk") && tile_named(rt, "Shed")
    });
    assert!(
        !tile_named(&w.rt, "Workshop"),
        "the holder isn't one to move to"
    );
    let held = Arc::clone(workshop);
    w.until("the workshop's own list of moves", move |_| {
        held.answered("agent.moves") >= 2
    });
    if tile != "Desk" {
        // → steps from the first computer that can take it to the next.
        w.rt.key(KeyEvent {
            key: Key::Right,
            mods: Mods::default(),
        });
        crate::screen_tests::settle(&mut w.rt, 2);
    }
    let name = w.rt.state.agent(&w.agent).unwrap().name.clone();
    assert!(
        drawn(
            &w.rt,
            &format!(
                "Move {name} from Workshop to {tile}. This computer asks you to verify it\u{2019}s you."
            )
        ),
        "the confirmation names both computers"
    );
    crate::gate::take_authorized();
    if hold {
        workshop.hold();
    }
    press_on(w, START);
    let held = Arc::clone(workshop);
    w.until("the start on the workshop", move |_| {
        count(&held, "agent.move") == 1
    });
}

/// The start the workshop was asked, checked as a change for `agent` to
/// `to`, the one the press authorised.
fn started(workshop: &Recorder, agent: &str, to: &str) -> String {
    let starts = asked(workshop, "agent.move");
    assert_eq!(starts.len(), 1, "the start reached the workshop once");
    let (params, write) = &starts[0];
    assert!(write, "the start is a change");
    assert_eq!(params["agent_id"], json!(agent));
    assert_eq!(params["to"], json!(to));
    let key = params["request_key"]
        .as_str()
        .expect("a request key")
        .to_owned();
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one change");
    assert_eq!(authorized[0].kind, "agent.move");
    assert!(
        authorized[0].target.contains(WORKSHOP),
        "the press names the computer it goes to: {}",
        authorized[0].target
    );
    key
}

/// Has the dialog read the move again, as a notice of the location watch
/// does, and waits until `recorder` answered one more status read.
fn read_again(w: &mut Paired, recorder: &Arc<Recorder>) {
    let before = recorder.answered("agent.move_status");
    w.rt.update(|s, _| s.data.where_notices += 1);
    let held = Arc::clone(recorder);
    w.until("the move read again", move |_| {
        held.answered("agent.move_status") > before
    });
    w.idle();
}

/// The status reads `recorder` was asked, each checked as a read of the
/// followed move.
fn status_reads(recorder: &Recorder) -> usize {
    let reads = asked(recorder, "agent.move_status");
    for (params, write) in &reads {
        assert!(!write, "a status read is a read");
        assert_eq!(params["cut_id"], json!(CUT));
    }
    reads.len()
}

/// The start reply can draw “Moving to…” before the first status read
/// even leaves the app. Stop needs the record from the computer that
/// started the move, not just the destination from the start reply.
fn wait_for_stop(w: &mut Paired, origin: &Recorder, title: &str) {
    w.until("the first move status and Stop before the handover", |rt| {
        origin.answered("agent.move_status") > 0 && drawn(rt, title) && shows(rt, STOP)
    });
    assert!(status_reads(origin) >= 1);
}

/// Gives the window the workshop's link `workshop` and the shed's `shed`:
/// a new link replaces the workshop's earlier one.
fn link_computers(w: &mut Paired, workshop: (&str, &Arc<Recorder>), shed: &Arc<Recorder>) {
    let (fingerprint, workshop) = (workshop.0.to_owned(), Arc::clone(workshop.1));
    let shed = Arc::clone(shed);
    w.rt.update(move |s, _| {
        s.data.links.stand_in(
            &[(fingerprint.as_str(), WORKSHOP_BOX), (SHED, SHED_BOX)],
            [
                (fingerprint.clone(), Some(workshop.link())),
                (SHED.to_owned(), Some(shed.link())),
            ],
        );
    });
}

fn generation(w: &Paired, computer: &str) -> Option<u64> {
    w.rt.state
        .data
        .computer_bindings
        .get(computer)
        .map(|link| link.number)
}

fn place_held_here(s: &mut App, agent: &str) {
    let mut place = crate::source::reach::tests::elsewhere(agent, HERE_BOX, "Desk");
    place.status = "held_here".into();
    s.data.places.by_agent.insert(agent.to_owned(), place);
}

#[test]
fn reopening_after_an_abort_retires_the_start_without_a_status_offer() {
    let agent = focus_agent();
    let workshop = mover(&agent, "preparing", DESK);
    let shed = mover(&agent, "published", DESK);
    let mut w = held_on(&workshop, &shed);
    start_to(&mut w, &workshop, "Desk", false);
    let key = started(&workshop, &agent, HERE_BOX);
    wait_for_stop(&mut w, &workshop, "Moving to Desk");
    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.idle();
    let before = status_reads(&workshop);
    assert_eq!(kept(&w, &agent).unwrap().cut.as_deref(), Some(CUT));
    workshop.replace_reply_when(
        "agent.moves",
        json!({}),
        &result(json!({"moves":[keyed(&agent,"aborted",DESK,&key)]})),
    );
    let offers: Vec<_> = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| *op != AgentMoveStatus)
        .collect();
    workshop.offer(&offers);
    open_in(&mut w, None);
    w.until("the holder's terminal row", |rt| drawn(rt, rules::STOPPED));
    assert!(kept(&w, &agent).is_none());
    assert_eq!(status_reads(&workshop), before);
    assert!(!shows(&w.rt, MOVE));
    workshop.offer(DETAILS_OFFERS);
    w.until("Move is available again", |rt| shows(rt, MOVE));
    assert_eq!(count(&workshop, "agent.move"), 1);
    assert_eq!(count(&workshop, "agent.move_abort"), 0);
    assert_eq!(moves_asked(&w.here), 0);
}

#[test]
fn a_move_to_this_computer_starts_on_the_holder_and_is_followed_and_stopped_only_there() {
    let agent = focus_agent();
    let workshop = mover(&agent, "published", DESK);
    let shed = mover(&agent, "published", DESK);
    let mut w = held_on(&workshop, &shed);
    start_to(&mut w, &workshop, "Desk", false);
    let key = started(&workshop, &agent, HERE_BOX);
    assert!(!key.is_empty());
    // The choice was read on the workshop, as reads.
    for method in ["agent.archive_targets", "agent.moves"] {
        let reads = asked(&workshop, method);
        assert!(!reads.is_empty(), "{method} was read on the workshop");
        assert!(reads.iter().all(|(_, write)| !write), "{method} is a read");
    }
    wait_for_stop(&mut w, &workshop, "Moving to Desk");
    assert!(drawn(&w.rt, "Clearing its copy on Workshop"));

    // This computer takes the Alfonso over.
    let held = agent.clone();
    w.rt.update(move |s, _| place_held_here(s, &held));
    w.until("this computer holding it", |rt| {
        rt.state.data.shown_source(&rt.state.windows.first().focus) == ShownSource::Local
    });
    read_again(&mut w, &workshop);
    assert!(!shows(&w.rt, STOP), "no Stop after the handover");
    assert!(drawn(&w.rt, "It can\u{2019}t be stopped now"));
    assert!(drawn(&w.rt, "Clearing its copy on Workshop"));
    press_on(&mut w, STOP);
    w.idle();

    assert_eq!(count(&workshop, "agent.move"), 1, "never started twice");
    assert_eq!(count(&workshop, "agent.move_abort"), 0);
    assert!(
        crate::gate::take_authorized().is_empty(),
        "no further press"
    );
    assert_eq!(moves_asked(&w.here), 0, "nothing of the move asked here");
    assert_eq!(moves_asked(&shed), 0, "nothing asked of the shed");
}

#[test]
fn a_move_to_a_third_computer_is_stopped_on_the_holder_it_started_on() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", TO_SHED);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&workshop, &shed);
    start_to(&mut w, &workshop, "Shed", false);
    started(&workshop, &agent, SHED_BOX);
    wait_for_stop(&mut w, &workshop, "Moving to Shed");
    press_on(&mut w, STOP);
    let held = Arc::clone(&workshop);
    w.until("the stop on the workshop", move |_| {
        held.answered("agent.move_abort") == 1
    });
    let stops = asked(&workshop, "agent.move_abort");
    assert_eq!(stops.len(), 1);
    let (params, write) = &stops[0];
    assert!(write, "a stop is a change");
    assert_eq!(params["cut_id"], json!(CUT));
    assert!(params["request_key"].is_string());
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, "agent.move_abort");
    assert!(authorized[0].target.contains(WORKSHOP));
    w.until("the stop under way", |rt| drawn(rt, rules::STOPPING));

    // The shed takes it over: the move is still read on the workshop.
    let computers = [
        (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
        (SHED, SHED_BOX, Some(&shed)),
    ];
    w.hold_elsewhere(&agent, &computers, (SHED_BOX, "Shed"));
    w.until("the shed holding it", |rt| {
        matches!(
            rt.state.data.shown_source(&rt.state.windows.first().focus),
            ShownSource::Paired(holder) if holder.fingerprint == SHED
        )
    });
    let before = status_reads(&workshop);
    read_again(&mut w, &workshop);
    assert!(status_reads(&workshop) > before);
    assert!(!shows(&w.rt, STOP));
    assert_eq!(count(&workshop, "agent.move"), 1);
    assert_eq!(count(&workshop, "agent.move_abort"), 1);
    for (who, recorder) in [("the shed", &shed), ("this computer", &w.here)] {
        for method in ["agent.move", "agent.move_abort", "agent.move_status"] {
            assert_eq!(count(recorder, method), 0, "{method} reached {who}");
        }
    }
}

#[test]
fn a_move_from_this_computer_stays_this_computers_after_the_handover() {
    let agent = focus_agent();
    let workshop = mover(&agent, "published", (WORKSHOP_BOX, "Workshop"));
    let shed = computer(&[&agent]);
    let mut w = window_with_recorder(|s, agent, here| {
        answer_moves(here, agent, "published", (WORKSHOP_BOX, "Workshop"));
        s.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX), (SHED, SHED_BOX)],
            [
                (WORKSHOP.to_owned(), Some(workshop.link())),
                (SHED.to_owned(), Some(shed.link())),
            ],
        );
        place_held_here(s, agent);
    });
    settled(&mut w);
    open_in(&mut w, None);
    let here = Arc::clone(&w.here);
    assert!(shows(&w.rt, MOVE));
    crate::gate::take_authorized();
    press_on(&mut w, MOVE);
    w.until("this computer's list of computers", |rt| {
        tile_named(rt, "Workshop") && tile_named(rt, "Shed")
    });
    assert!(
        !tile_named(&w.rt, "Desk"),
        "this computer isn't one to move to"
    );
    press_on(&mut w, START);
    let held = Arc::clone(&here);
    w.until("the start here", move |_| held.answered("agent.move") == 1);
    let starts = asked(&here, "agent.move");
    assert_eq!(starts.len(), 1);
    assert!(starts[0].1, "the start is a change");
    assert_eq!(starts[0].0["to"], json!(WORKSHOP_BOX));
    wait_for_stop(&mut w, &here, "Moving to Workshop");
    assert!(drawn(&w.rt, "Clearing its copy on this"));

    // The workshop takes it over: the move is still this computer's.
    w.hold_elsewhere(
        &agent,
        &[
            (WORKSHOP, WORKSHOP_BOX, Some(&workshop)),
            (SHED, SHED_BOX, Some(&shed)),
        ],
        (WORKSHOP_BOX, "Workshop"),
    );
    w.until("the workshop holding it", |rt| {
        matches!(
            rt.state.data.shown_source(&rt.state.windows.first().focus),
            ShownSource::Paired(_)
        )
    });
    let before = status_reads(&here);
    read_again(&mut w, &here);
    assert!(status_reads(&here) > before);
    assert!(!shows(&w.rt, STOP), "no Stop after the handover");
    assert!(drawn(&w.rt, "It can\u{2019}t be stopped now"));
    press_on(&mut w, STOP);
    w.idle();
    assert_eq!(count(&here, "agent.move"), 1);
    assert_eq!(count(&here, "agent.move_abort"), 0);
    assert_eq!(crate::gate::take_authorized().len(), 1, "the start alone");
    for method in ["agent.move", "agent.move_abort", "agent.move_status"] {
        assert_eq!(count(&workshop, method), 0, "{method} reached the workshop");
        assert_eq!(count(&shed, method), 0, "{method} reached the shed");
    }
}

#[test]
fn a_fresh_opening_follows_the_move_leaving_the_holder_and_passes_over_a_receivers_record() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", TO_SHED);
    let mut decoy = record(&agent, "preparing", (WORKSHOP_BOX, "Workshop"));
    decoy["side"] = json!("receiver");
    decoy["cut_id"] = json!("9".repeat(32));
    workshop.replace_reply_when(
        "agent.moves",
        json!({}),
        &result(json!({"moves": [decoy, record(&agent, "sealed", TO_SHED)]})),
    );
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&workshop, &shed);
    w.until("the move found on the workshop", |rt| {
        drawn(rt, "Moving to Shed")
    });
    read_again(&mut w, &workshop);
    assert!(status_reads(&workshop) >= 1, "followed where it was found");
    assert!(shows(&w.rt, STOP), "the workshop still holds it");
    assert!(!shows(&w.rt, MOVE), "no second move is offered");
    for recorder in [&workshop, &shed, &w.here] {
        assert_eq!(count(recorder, "agent.move"), 0, "no new start");
        assert_eq!(count(recorder, "agent.move_abort"), 0);
    }
    assert_eq!(moves_asked(&w.here), 0, "nothing of it asked here");
    assert_eq!(moves_asked(&shed), 0, "nothing of it asked of the shed");
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn details_opened_after_a_move_from_here_handed_over_still_show_it() {
    let agent = focus_agent();
    let workshop = computer(&[&agent]);
    let mut receiving = record(&agent, "published", DESK);
    receiving["side"] = json!("receiver");
    workshop.reply("agent.moves", result(json!({"moves": [receiving]})));
    workshop.offer(DETAILS_OFFERS);
    let link = Arc::clone(&workshop);
    let mut w = window_with_recorder(move |s, agent, here| {
        let to = (WORKSHOP_BOX, "Workshop");
        answer_moves(here, agent, "published", to);
        here.replace_reply_when(
            "agent.moves",
            json!({}),
            &result(json!({"moves": [record(agent, "published", to)]})),
        );
        place_elsewhere(
            s,
            agent,
            &[(WORKSHOP, WORKSHOP_BOX, Some(&link))],
            (WORKSHOP_BOX, "Workshop"),
        );
        // This computer's own place says the move leaves from here.
        s.data.places.by_agent.get_mut(agent).unwrap().moving = Some(alfonso_core::model::Moving {
            side: "source".into(),
            peer: Some(WORKSHOP_BOX.into()),
            peer_name: Some("Workshop".into()),
        });
    });
    settled(&mut w);
    crate::gate::take_authorized();
    open_in(&mut w, None);
    w.until("the move from here", |rt| drawn(rt, "Moving to Workshop"));
    let held = Arc::clone(&workshop);
    w.until("the workshop's own list", move |_| {
        held.answered("agent.moves") >= 1
    });
    w.idle();
    assert!(drawn(&w.rt, "It can\u{2019}t be stopped now"));
    assert!(!shows(&w.rt, STOP));
    let found = asked(&w.here, "agent.moves");
    assert_eq!(found.len(), 1, "this computer's moves read once");
    assert!(!found[0].1);
    let here = Arc::clone(&w.here);
    read_again(&mut w, &here);
    for method in ["agent.move", "agent.move_abort", "agent.move_status"] {
        assert_eq!(count(&workshop, method), 0, "{method} reached the workshop");
    }
    assert_eq!(count(&w.here, "agent.move"), 0, "no new start");
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn a_new_link_reads_the_move_afresh_and_a_computer_paired_again_is_unavailable() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", TO_SHED);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&workshop, &shed);
    start_to(&mut w, &workshop, "Shed", false);
    started(&workshop, &agent, SHED_BOX);
    w.until("the move's progress", |rt| {
        drawn(rt, "Moving to Shed") && shows(rt, STOP)
    });
    w.idle();
    let first = generation(&w, WORKSHOP).unwrap();

    // A read over the old link is on its way, with an ending it must never
    // show, when the link is replaced.
    workshop.replace_reply_when(
        "agent.move_status",
        json!({}),
        &result(record(&agent, "aborted", TO_SHED)),
    );
    workshop.hold();
    let reads = status_reads(&workshop);
    w.rt.update(|s, _| s.data.where_notices += 1);
    let held = Arc::clone(&workshop);
    w.until("a read on its way", move |_| {
        count(&held, "agent.move_status") > reads
    });
    let again = mover(&agent, "sealed", TO_SHED);
    link_computers(&mut w, (WORKSHOP, &again), &shed);
    w.until("the workshop's new link", |rt| {
        rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .is_some_and(|link| link.number != first)
    });
    let held = Arc::clone(&again);
    w.until("the move read afresh over the new link", move |_| {
        held.answered("agent.move_status") >= 1
    });
    w.until("Stop again", |rt| shows(rt, STOP));
    workshop.answer();
    w.idle();
    assert!(
        drawn(&w.rt, "Moving to Shed"),
        "the old link's frame dropped"
    );
    assert!(!drawn(&w.rt, rules::STOPPED));
    status_reads(&again);
    assert_eq!(count(&again, "agent.move"), 0, "the start never sent again");
    assert_eq!(count(&again, "agent.move_abort"), 0);
    assert_eq!(count(&workshop, "agent.move"), 1);

    // The workshop is paired again, under another fingerprint: the move's
    // computer can't be reached, and nothing is asked of the new pairing.
    let repaired = mover(&agent, "sealed", TO_SHED);
    link_computers(&mut w, ("workshop-again", &repaired), &shed);
    w.until("the move's computer gone", |rt| {
        drawn(rt, "Workshop can\u{2019}t be reached right now.")
    });
    assert!(!shows(&w.rt, STOP));
    w.rt.update(|s, _| s.data.where_notices += 1);
    w.idle();
    for method in ["agent.move", "agent.move_abort", "agent.move_status"] {
        assert_eq!(
            count(&repaired, method),
            0,
            "{method} asked of the new pairing"
        );
        assert_eq!(count(&w.here, method), 0, "{method} asked here");
    }
    assert_eq!(count(&again, "agent.move"), 0);
    assert_eq!(count(&workshop, "agent.move"), 1);
}

#[test]
fn a_start_answered_over_a_replaced_link_or_lost_is_never_sent_again() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", TO_SHED);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&workshop, &shed);
    // The start's answer is held while the workshop's link is replaced.
    start_to(&mut w, &workshop, "Shed", true);
    started(&workshop, &agent, SHED_BOX);
    let first = generation(&w, WORKSHOP).unwrap();
    let again = mover(&agent, "sealed", TO_SHED);
    link_computers(&mut w, (WORKSHOP, &again), &shed);
    w.until("the workshop's new link", |rt| {
        rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .is_some_and(|link| link.number != first)
    });
    workshop.answer();
    let held = Arc::clone(&again);
    w.until("the move read afresh over the new link", move |_| {
        held.answered("agent.move_status") >= 1
    });
    w.until("the move's progress", |rt| {
        drawn(rt, "Moving to Shed") && shows(rt, STOP)
    });
    w.idle();
    assert_eq!(count(&workshop, "agent.move"), 1);
    assert_eq!(count(&again, "agent.move"), 0, "the start never sent again");
    assert_eq!(
        count(&workshop, "agent.move_status"),
        0,
        "nothing read over the old link after it was replaced"
    );
    status_reads(&again);

    // A start whose answer is lost says so, and waits for a press.
    let agent = focus_agent();
    let lost = mover(&agent, "sealed", TO_SHED);
    lost.replace_answer(
        "agent.move",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&lost, &shed);
    start_to(&mut w, &lost, "Shed", false);
    started(&lost, &agent, SHED_BOX);
    w.until("the lost answer", |rt| {
        drawn(rt, alfonso_core::panes::details_dialog::UNANSWERED)
    });
    w.rt.update(|s, _| s.data.where_notices += 1);
    w.idle();
    assert_eq!(count(&lost, "agent.move"), 1, "never sent again by itself");
    assert_eq!(count(&lost, "agent.move_status"), 0, "no move to follow");
    assert_eq!(moves_asked(&shed), 0);
    assert_eq!(count(&w.here, "agent.move"), 0);
}

#[test]
fn a_status_asked_before_a_stop_never_undoes_the_stopped_move() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", TO_SHED);
    let mut stopped = record(&agent, "aborted", TO_SHED);
    stopped["abort_requested"] = json!({"detail": null, "reason": "operator"});
    stopped["reason"] = json!("operator");
    workshop.replace_reply_when("agent.move_abort", json!({}), &result(stopped));
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&workshop, &shed);
    start_to(&mut w, &workshop, "Shed", false);
    started(&workshop, &agent, SHED_BOX);
    w.until("the move's progress", |rt| {
        drawn(rt, "Moving to Shed") && shows(rt, STOP)
    });
    // A status read and then a stop are on their way together.
    workshop.hold();
    let reads = status_reads(&workshop);
    w.rt.update(|s, _| s.data.where_notices += 1);
    let held = Arc::clone(&workshop);
    w.until("a read on its way", move |_| {
        count(&held, "agent.move_status") > reads
    });
    press_on(&mut w, STOP);
    let held = Arc::clone(&workshop);
    w.until("the stop on its way", move |_| {
        count(&held, "agent.move_abort") == 1
    });
    workshop.answer();
    w.until("the move stopped", |rt| drawn(rt, rules::STOPPED));
    w.idle();
    read_again(&mut w, &workshop);
    assert!(drawn(&w.rt, rules::STOPPED), "the ending stays");
    assert!(!shows(&w.rt, STOP), "Stop stays off");
    assert_eq!(count(&workshop, "agent.move_abort"), 1, "no further change");
    assert_eq!(count(&workshop, "agent.move"), 1);
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "the stop's one press"
    );
}

#[test]
fn a_start_still_on_its_way_when_the_details_close_is_followed_where_it_was_sent() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", TO_SHED);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&workshop, &shed);
    start_to(&mut w, &workshop, "Shed", true);
    started(&workshop, &agent, SHED_BOX);
    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.idle();
    // Opened again while the start is on its way: it waits for that start.
    open_in(&mut w, None);
    w.until("the start waited for", |rt| {
        drawn(rt, "Checking with Workshop\u{2026}")
    });
    assert!(!shows(&w.rt, MOVE), "no second start is offered");
    workshop.answer();
    w.until("the move followed on the workshop", |rt| {
        drawn(rt, "Moving to Shed") && shows(rt, STOP)
    });
    w.idle();
    assert!(status_reads(&workshop) >= 1);
    assert_eq!(count(&workshop, "agent.move"), 1, "never started twice");
    for recorder in [&shed, &w.here] {
        assert_eq!(moves_asked(recorder), 0);
    }
    assert!(crate::gate::take_authorized().is_empty());
}

#[test]
fn another_computer_picked_while_a_start_waits_changes_nothing() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", DESK);
    let shed = mover(&agent, "sealed", DESK);
    let mut w = held_on(&workshop, &shed);
    // The start waits on the workshop, as while it asks the person here.
    start_to(&mut w, &workshop, "Desk", true);
    let name = w.rt.state.agent(&agent).unwrap().name.clone();
    w.rt.key(KeyEvent {
        key: Key::Right,
        mods: Mods::default(),
    });
    crate::screen_tests::settle(&mut w.rt, 2);
    assert!(
        drawn(
            &w.rt,
            &format!(
                "Move {name} from Workshop to Desk. This computer asks you to verify it\u{2019}s you."
            )
        ),
        "the pick stays on the computer confirmed"
    );
    press_on(&mut w, START);
    workshop.answer();
    w.until("the move's progress", |rt| drawn(rt, "Moving to Desk"));
    w.idle();
    started(&workshop, &agent, HERE_BOX);
    assert_eq!(moves_asked(&shed), 0);
}

/// What holds the workshop's conflict key for moves of `agent`, as a
/// control that follows no attempt sees it.
fn workshop_key(w: &Paired, agent: &str) -> Conflict {
    let key = ConflictKey::Agent {
        origin: alfonso_core::panes::details_dialog::remote_actions::Pair {
            member: WORKSHOP_BOX.into(),
            fingerprint: WORKSHOP.into(),
            pairing_id: None,
        },
        agent: agent.into(),
    };
    w.rt.state
        .data
        .details_actions
        .in_flight
        .conflict(&key, None)
}

/// The start of `agent` this app keeps, when it keeps one.
fn kept(
    w: &Paired,
    agent: &str,
) -> Option<crate::source::agent_dialogs::details::change::MoveStart> {
    w.rt.state.data.details_actions.move_start(agent).cloned()
}

/// The workshop's record of the start sent with `key` to `to`.
fn keyed(agent: &str, step: &str, to: (&str, &str), key: &str) -> Value {
    let mut record = record(agent, step, to);
    record["request_key"] = json!(key);
    record
}

/// Has the dialog read the move's starting computer's list of moves again,
/// as a notice of the location watch does, and waits for that read.
fn listed_again(w: &mut Paired, recorder: &Arc<Recorder>) {
    let before = recorder.answered("agent.moves");
    w.rt.update(|s, _| s.data.where_notices += 1);
    let held = Arc::clone(recorder);
    w.until("the list of moves read again", move |_| {
        held.answered("agent.moves") > before
    });
    w.idle();
}

/// A start to `tile` whose answer the workshop loses: it says so, and the
/// workshop's own list of moves, which doesn't show it yet, is read for it.
/// Returns the start's request key.
fn lost_start(w: &mut Paired, workshop: &Arc<Recorder>, tile: &str, to: &str) -> String {
    workshop.replace_answer(
        "agent.move",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    let agent = w.agent.clone();
    start_to(w, workshop, tile, false);
    let key = started(workshop, &agent, to);
    w.until("the lost answer", |rt| {
        drawn(rt, alfonso_core::panes::details_dialog::UNANSWERED)
    });
    let held = Arc::clone(workshop);
    w.until("the workshop's list read for the start", move |_| {
        held.answered("agent.moves") >= 3
    });
    w.idle();
    let moves = asked(workshop, "agent.moves");
    assert!(
        moves.iter().all(|(_, write)| !write),
        "a list read is a read"
    );
    assert_eq!(workshop_key(w, &agent), Conflict::OtherAttempt, "held");
    let start = kept(w, &agent).expect("the lost start is kept");
    assert!(start.lost && start.cut.is_none());
    assert_eq!(start.to, to);
    key
}

#[test]
fn a_lost_start_is_found_where_it_was_sent_and_followed_after_a_close_and_a_handover() {
    let agent = focus_agent();
    let workshop = mover(&agent, "published", DESK);
    let shed = mover(&agent, "published", DESK);
    let mut w = held_on(&workshop, &shed);
    let key = lost_start(&mut w, &workshop, "Desk", HERE_BOX);
    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.idle();

    // It did start, and this computer took the Alfonso over meanwhile.
    let mut receiving = record(&agent, "published", DESK);
    receiving["side"] = json!("receiver");
    receiving["request_key"] = json!(null);
    workshop.replace_reply_when(
        "agent.moves",
        json!({}),
        &result(json!({"moves": [receiving, keyed(&agent, "published", DESK, &key)]})),
    );
    let held = agent.clone();
    w.rt.update(move |s, _| place_held_here(s, &held));
    let before = workshop.answered("agent.moves");
    w.idle();
    assert_eq!(
        workshop.answered("agent.moves"),
        before,
        "nothing is read while no window shows it"
    );
    assert!(
        !w.rt
            .state
            .data
            .details_actions
            .offers
            .watched()
            .contains(WORKSHOP),
        "nor are the workshop's offers observed"
    );

    open_in(&mut w, None);
    w.until("the move found and followed", |rt| {
        drawn(rt, "Moving to Desk")
    });
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::Clear,
        "the proof releases it"
    );
    let start = kept(&w, &agent).expect("the start is kept while it runs");
    assert_eq!(start.cut.as_deref(), Some(CUT));
    assert!(!start.lost);
    read_again(&mut w, &workshop);
    assert!(status_reads(&workshop) >= 1, "followed where it started");
    assert!(!shows(&w.rt, STOP), "handed over: no Stop");
    assert!(drawn(&w.rt, "It can\u{2019}t be stopped now"));
    assert_eq!(count(&workshop, "agent.move"), 1, "never sent again");
    assert_eq!(moves_asked(&w.here), 0);
    assert_eq!(moves_asked(&shed), 0);
}

#[test]
fn a_record_with_another_key_or_computer_is_never_taken_for_a_lost_start() {
    let agent = focus_agent();
    let workshop = mover(&agent, "published", DESK);
    let shed = mover(&agent, "published", DESK);
    let mut w = held_on(&workshop, &shed);
    let key = lost_start(&mut w, &workshop, "Desk", HERE_BOX);
    workshop.replace_reply_when(
        "agent.moves",
        json!({}),
        &result(json!({"moves": [
            keyed(&agent, "published", DESK, "another-key"),
            keyed(&agent, "published", TO_SHED, &key),
        ]})),
    );
    listed_again(&mut w, &workshop);
    assert!(drawn(
        &w.rt,
        alfonso_core::panes::details_dialog::UNANSWERED
    ));
    assert!(!drawn(&w.rt, "Moving to"));
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::OtherAttempt,
        "still held"
    );
    let start = kept(&w, &agent).unwrap();
    assert!(start.lost && start.cut.is_none());
    assert_eq!(count(&workshop, "agent.move_status"), 0, "nothing followed");
    assert_eq!(count(&workshop, "agent.move"), 1, "never sent again");
}

#[test]
fn a_start_answered_after_its_details_closed_is_followed_there_when_they_open_again() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", TO_SHED);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&workshop, &shed);
    start_to(&mut w, &workshop, "Shed", true);
    started(&workshop, &agent, SHED_BOX);
    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.idle();
    workshop.answer();
    w.until("the start's answer kept", |rt| {
        let agent = rt.state.windows.first().focus.to_string();
        rt.state
            .data
            .details_actions
            .move_start(&agent)
            .is_some_and(|start| start.cut.as_deref() == Some(CUT) && !start.in_flight)
    });
    w.idle();
    assert_eq!(
        count(&workshop, "agent.move_status"),
        0,
        "nothing read closed"
    );
    assert!(
        !w.rt
            .state
            .data
            .details_actions
            .offers
            .watched()
            .contains(WORKSHOP)
    );
    open_in(&mut w, None);
    w.until("the move followed on the workshop", |rt| {
        drawn(rt, "Moving to Shed") && shows(rt, STOP)
    });
    assert!(status_reads(&workshop) >= 1);
    assert_eq!(count(&workshop, "agent.move"), 1, "never started twice");
    assert_eq!(moves_asked(&shed), 0);
    assert_eq!(moves_asked(&w.here), 0);
}

#[test]
fn a_lost_stop_is_settled_only_by_a_status_that_shows_it_was_asked() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", TO_SHED);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&workshop, &shed);
    start_to(&mut w, &workshop, "Shed", false);
    started(&workshop, &agent, SHED_BOX);
    w.until("the move's progress", |rt| {
        drawn(rt, "Moving to Shed") && shows(rt, STOP)
    });
    workshop.replace_answer(
        "agent.move_abort",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    press_on(&mut w, STOP);
    w.until("the lost stop", |rt| {
        drawn(rt, alfonso_core::panes::details_dialog::UNANSWERED)
    });
    let stops = asked(&workshop, "agent.move_abort");
    assert_eq!(stops.len(), 1);
    assert!(stops[0].1, "a stop is a change");
    assert_eq!(stops[0].0["cut_id"], json!(CUT));
    assert_eq!(workshop_key(&w, &agent), Conflict::OtherAttempt);

    // A status that still runs as before proves nothing.
    read_again(&mut w, &workshop);
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::OtherAttempt,
        "still held"
    );
    assert!(drawn(
        &w.rt,
        alfonso_core::panes::details_dialog::UNANSWERED
    ));

    // One that shows the stop was asked settles it.
    let mut asked_to_stop = record(&agent, "sealed", TO_SHED);
    asked_to_stop["abort_requested"] = json!({"detail": null, "reason": "operator"});
    workshop.replace_reply_when("agent.move_status", json!({}), &result(asked_to_stop));
    read_again(&mut w, &workshop);
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::Clear,
        "the proof releases it"
    );
    w.until("the stop under way", |rt| drawn(rt, rules::STOPPING));
    assert!(!drawn(
        &w.rt,
        alfonso_core::panes::details_dialog::UNANSWERED
    ));
    assert_eq!(count(&workshop, "agent.move_abort"), 1, "never sent again");
    assert_eq!(
        crate::gate::take_authorized().len(),
        1,
        "the stop's one press"
    );
}

#[test]
fn try_again_under_a_stuck_stop_is_settled_only_by_a_status_that_moved_on() {
    let agent = focus_agent();
    let workshop = mover(&agent, "sealed", TO_SHED);
    let mut stuck = record(&agent, "sealed", TO_SHED);
    stuck["status"] = json!("abort_stuck");
    stuck["abort_requested"] = json!({"detail": null, "reason": "operator"});
    workshop.replace_reply_when("agent.move_status", json!({}), &result(stuck));
    workshop.replace_answer(
        "agent.move_abort",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = held_on(&workshop, &shed);
    start_to(&mut w, &workshop, "Shed", false);
    started(&workshop, &agent, SHED_BOX);
    w.until("the stuck stop", |rt| shows(rt, TRY_AGAIN));
    assert!(!shows(&w.rt, STOP), "Stop isn't offered under a stuck stop");
    press_on(&mut w, TRY_AGAIN);
    w.until("the lost try", |rt| {
        drawn(rt, alfonso_core::panes::details_dialog::UNANSWERED)
    });
    let tries = asked(&workshop, "agent.move_abort");
    assert_eq!(tries.len(), 1);
    assert!(tries[0].1, "a try is a change");
    assert_eq!(tries[0].0["cut_id"], json!(CUT));
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(authorized[0].kind, "agent.move_abort");
    assert_eq!(workshop_key(&w, &agent), Conflict::OtherAttempt);

    // Still stuck says nothing of the try.
    read_again(&mut w, &workshop);
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::OtherAttempt,
        "still held"
    );

    // Stopped: the try went through, and the move ended.
    let mut stopped = record(&agent, "aborted", TO_SHED);
    stopped["abort_requested"] = json!({"detail": null, "reason": "operator"});
    stopped["reason"] = json!("operator");
    workshop.replace_reply_when("agent.move_status", json!({}), &result(stopped));
    read_again(&mut w, &workshop);
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::Clear,
        "the proof releases it"
    );
    w.until("the move stopped", |rt| drawn(rt, rules::STOPPED));
    assert!(
        kept(&w, &agent).is_none(),
        "an ended move is no longer kept"
    );
    assert_eq!(count(&workshop, "agent.move_abort"), 1, "never sent again");
}

/// The workshop holds `agent`, and a move of it to the shed that another
/// computer started is under way there; every stop it is sent is lost.
fn external_move(agent: &str) -> Arc<Recorder> {
    let workshop = mover(agent, "sealed", TO_SHED);
    workshop.replace_reply_when(
        "agent.moves",
        json!({}),
        &result(json!({"moves": [record(agent, "sealed", TO_SHED)]})),
    );
    workshop.replace_answer(
        "agent.move_abort",
        json!({}),
        Err(PairedError::Failed(PairedFailure::TimedOut)),
    );
    workshop
}

/// The details open on the move found on the workshop, with Stop offered.
fn following_external(workshop: &Arc<Recorder>, shed: &Arc<Recorder>) -> Paired {
    let mut w = held_on(workshop, shed);
    w.until("the move found on the workshop", |rt| {
        drawn(rt, "Moving to Shed") && shows(rt, STOP)
    });
    w
}

/// The stop or try of `agent` this app keeps, when it keeps one.
fn kept_abort(
    w: &Paired,
    agent: &str,
) -> Option<crate::source::agent_dialogs::details::change::MoveAbort> {
    w.rt.state.data.details_actions.move_abort(agent).cloned()
}

fn asked_to_stop(agent: &str) -> Value {
    let mut record = record(agent, "sealed", TO_SHED);
    record["abort_requested"] = json!({"detail": null, "reason": "operator"});
    record
}

#[test]
fn a_lost_stop_of_a_move_started_elsewhere_is_settled_after_the_details_open_again() {
    let agent = focus_agent();
    let workshop = external_move(&agent);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = following_external(&workshop, &shed);
    crate::gate::take_authorized();
    press_on(&mut w, STOP);
    w.until("the lost stop", |rt| {
        drawn(rt, alfonso_core::panes::details_dialog::UNANSWERED)
    });
    let abort = kept_abort(&w, &agent).expect("the stop is kept");
    assert!(abort.lost && !abort.in_flight);
    assert_eq!(abort.cut, CUT);
    assert_eq!(abort.origin.pair.fingerprint, WORKSHOP);
    assert!(kept(&w, &agent).is_none(), "no start is made up for it");

    // Another Alfonso's record, or the receiving side's, with the move's
    // id, settles nothing and shows nothing.
    let mut other = record(&agent, "aborted", TO_SHED);
    other["agent_id"] = json!("agent_0000000000000099");
    let mut receiving = record(&agent, "aborted", TO_SHED);
    receiving["side"] = json!("receiver");
    for impostor in [other, receiving] {
        workshop.replace_reply_when("agent.move_status", json!({}), &result(impostor));
        read_again(&mut w, &workshop);
        assert_eq!(
            workshop_key(&w, &agent),
            Conflict::OtherAttempt,
            "still held"
        );
        assert!(!drawn(&w.rt, rules::STOPPED), "nothing shown of it");
        assert!(drawn(
            &w.rt,
            alfonso_core::panes::details_dialog::UNANSWERED
        ));
        assert!(kept_abort(&w, &agent).is_some());
    }

    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.idle();
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::OtherAttempt,
        "held while closed"
    );
    workshop.replace_reply_when(
        "agent.move_status",
        json!({}),
        &result(asked_to_stop(&agent)),
    );
    open_in(&mut w, None);
    w.until("the stop settled", |rt| {
        let agent = rt.state.windows.first().focus.to_string();
        rt.state.data.details_actions.move_abort(&agent).is_none()
    });
    w.until("the stop under way", |rt| drawn(rt, rules::STOPPING));
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::Clear,
        "the proof releases it"
    );
    assert!(!drawn(
        &w.rt,
        alfonso_core::panes::details_dialog::UNANSWERED
    ));
    assert_eq!(count(&workshop, "agent.move_abort"), 1, "exactly one stop");
    assert_eq!(crate::gate::take_authorized().len(), 1, "one press");
    assert_eq!(moves_asked(&shed), 0);
    assert_eq!(moves_asked(&w.here), 0);
}

#[test]
fn a_stop_lost_after_its_move_was_read_as_ended_is_settled_over_a_new_link_after_reopening() {
    let agent = focus_agent();
    let workshop = external_move(&agent);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = following_external(&workshop, &shed);
    let first = generation(&w, WORKSHOP).unwrap();
    // The stop's answer is on its way when the workshop's link is replaced
    // and the move is read there as ended.
    workshop.hold();
    press_on(&mut w, STOP);
    let held = Arc::clone(&workshop);
    w.until("the stop sent", move |_| {
        count(&held, "agent.move_abort") == 1
    });
    let again = mover(&agent, "aborted", TO_SHED);
    link_computers(&mut w, (WORKSHOP, &again), &shed);
    w.until("the ending read over the new link", |rt| {
        rt.state
            .data
            .computer_bindings
            .get(WORKSHOP)
            .is_some_and(|link| link.number != first)
            && drawn(rt, rules::STOPPED)
    });
    let abort = kept_abort(&w, &agent).expect("the stop still on its way is kept");
    assert!(abort.in_flight);
    w.rt.update(|s, _| s.close_dialog(FIRST));
    w.idle();
    // The stop's answer is lost while the details are closed.
    workshop.answer();
    w.until("the lost stop kept", |rt| {
        let agent = rt.state.windows.first().focus.to_string();
        rt.state
            .data
            .details_actions
            .move_abort(&agent)
            .is_some_and(|abort| abort.lost && !abort.in_flight)
    });
    assert_eq!(workshop_key(&w, &agent), Conflict::OtherAttempt);
    let before = again.answered("agent.move_status");
    w.idle();
    assert_eq!(
        again.answered("agent.move_status"),
        before,
        "nothing is read while closed"
    );

    open_in(&mut w, None);
    w.until("the stop settled", |rt| {
        let agent = rt.state.windows.first().focus.to_string();
        rt.state.data.details_actions.move_abort(&agent).is_none()
    });
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::Clear,
        "the proof releases it"
    );
    w.until("the ending shown", |rt| drawn(rt, rules::STOPPED));
    assert_eq!(count(&workshop, "agent.move_abort"), 1, "exactly one stop");
    assert_eq!(count(&again, "agent.move_abort"), 0, "never sent again");
    status_reads(&again);
}

#[test]
fn a_read_asked_before_a_stop_was_tried_again_settles_neither_the_key_nor_the_stop() {
    let agent = focus_agent();
    let workshop = external_move(&agent);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = following_external(&workshop, &shed);
    crate::gate::take_authorized();
    press_on(&mut w, STOP);
    w.until("the lost stop", |rt| {
        drawn(rt, alfonso_core::panes::details_dialog::UNANSWERED)
    });
    // A read is asked after the first stop was lost, and held; then the
    // person tries the same stop again.
    workshop.replace_reply_when(
        "agent.move_status",
        json!({}),
        &result(asked_to_stop(&agent)),
    );
    workshop.hold();
    let reads = count(&workshop, "agent.move_status");
    w.rt.update(|s, _| s.data.where_notices += 1);
    let held = Arc::clone(&workshop);
    w.until("a read on its way", move |_| {
        count(&held, "agent.move_status") > reads
    });
    press_on(&mut w, STOP);
    let held = Arc::clone(&workshop);
    w.until("the stop tried again", move |_| {
        count(&held, "agent.move_abort") == 2
    });
    let stops = asked(&workshop, "agent.move_abort");
    assert_eq!(stops[0].0, stops[1].0, "the same stop, under its own key");
    workshop.answer();
    w.until("the second stop lost too", |rt| {
        let agent = rt.state.windows.first().focus.to_string();
        rt.state
            .data
            .details_actions
            .move_abort(&agent)
            .is_some_and(|abort| abort.lost && !abort.in_flight)
            && drawn(rt, alfonso_core::panes::details_dialog::UNANSWERED)
    });
    w.idle();
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::OtherAttempt,
        "a read from before the second stop settles nothing"
    );
    assert!(kept_abort(&w, &agent).is_some(), "nor what is kept of it");

    // A read asked after the second stop was lost settles it.
    read_again(&mut w, &workshop);
    assert_eq!(workshop_key(&w, &agent), Conflict::Clear);
    assert!(kept_abort(&w, &agent).is_none());
    assert_eq!(
        count(&workshop, "agent.move_abort"),
        2,
        "only the two presses"
    );
    assert_eq!(crate::gate::take_authorized().len(), 2);
}

#[test]
fn a_lost_stop_pressed_again_and_answered_releases_its_key_after_two_presses_of_one_stop() {
    let agent = focus_agent();
    let workshop = external_move(&agent);
    let shed = mover(&agent, "sealed", TO_SHED);
    let mut w = following_external(&workshop, &shed);
    crate::gate::take_authorized();
    press_on(&mut w, STOP);
    w.until("the lost stop", |rt| {
        drawn(rt, alfonso_core::panes::details_dialog::UNANSWERED)
    });
    assert_eq!(workshop_key(&w, &agent), Conflict::OtherAttempt);
    // The same stop, pressed again, is answered this time.
    workshop.replace_answer(
        "agent.move_abort",
        json!({}),
        Ok(result(asked_to_stop(&agent))),
    );
    press_on(&mut w, STOP);
    w.until("the stop under way", |rt| drawn(rt, rules::STOPPING));
    w.idle();
    let stops = asked(&workshop, "agent.move_abort");
    assert_eq!(stops.len(), 2, "two presses, two sendings, no more");
    assert_eq!(stops[0].0, stops[1].0, "the same stop, under its own key");
    assert!(stops.iter().all(|(_, write)| *write), "each a change");
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 2, "two gated presses");
    assert!(
        authorized
            .iter()
            .all(|operation| operation.kind == "agent.move_abort")
    );
    assert_eq!(
        workshop_key(&w, &agent),
        Conflict::Clear,
        "the second sending's verdict releases the key"
    );
    assert!(kept_abort(&w, &agent).is_none(), "nothing kept of it");
    assert!(!drawn(
        &w.rt,
        alfonso_core::panes::details_dialog::UNANSWERED
    ));
    assert_eq!(moves_asked(&shed), 0);
    assert_eq!(moves_asked(&w.here), 0);
}
