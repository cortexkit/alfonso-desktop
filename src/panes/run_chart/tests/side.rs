use std::time::{Duration, Instant};

use super::*;
use crate::source::work_reads::Read;
use alfonso_core::wire::graph::Node;

fn wait(rt: &mut Runtime<App>, what: &str, ready: impl Fn(&Runtime<App>) -> bool) {
    let start = Instant::now();
    while !ready(rt) {
        assert!(
            start.elapsed() < Duration::from_secs(2),
            "did not see {what}"
        );
        rt.frame(0.);
    }
}

fn select<'a>(rt: &mut Runtime<App>, graph: &'a Graph, chosen: impl Fn(&Node) -> bool) -> &'a Node {
    let (at, node) = graph
        .nodes
        .iter()
        .enumerate()
        .find(|(_, node)| chosen(node))
        .unwrap();
    words_key(rt, "0");
    let card = format!("step-{at}");
    wait(rt, &card, |rt| rect_of(rt, &card).is_some());
    let rect = rect_of(rt, &card).unwrap();
    click(rt, rect);
    assert_eq!(picked(rt), node.id);
    node
}

fn session(node: &Node) -> SessionKey {
    let session = node.session.as_ref().unwrap();
    (session.harness.clone(), session.session.clone())
}

fn seat(node: &Node) -> bool {
    node.kind == "seat" && node.session.is_some()
}

#[test]
fn the_chart_routes_the_chat_by_harness_not_the_session_runner() {
    for harness in ["antigravity", "opencode2", "pi", "claude-code"] {
        let (graph, unreadable) = alfonso_core::wire::graph::graph(&serde_json::json!({
            "id":"run", "kind":"campaign", "title":"Recorder", "state":"done", "version":"1",
            "nodes":[{"id":"step", "kind":"execution", "label":"A task", "state":"done", "parents":[],
                "session":{"runner":"thalamus-harness", "harness":harness, "session":"worker-chat"}}]
        })).unwrap();
        assert!(unreadable.is_empty());
        let node = &graph.nodes[0];
        let (_, chat) = Subject::step("run", "owner", node).unwrap();
        assert_eq!(chat, (harness.to_owned(), "worker-chat".to_owned()));
        let worker = Worker::from_step(node).unwrap();
        assert_eq!(worker.key, chat);
        let context = worker.breakdown_session().unwrap();
        assert_eq!(context.harness, harness);
        assert_eq!(context.runner, "thalamus-harness");
        assert_eq!(context.session, "worker-chat");
    }
}

#[test]
fn a_refused_seat_stops_waiting_for_counts_without_hiding_its_model() {
    use alfonso_core::wire::{Op, transcript::NotReadable};
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    let step = select(&mut rt, &graph, |n| seat(n) && n.model.is_some());
    wait(&mut rt, "the side's session-facts placeholder", |rt| {
        rect_of(rt, "work-side-details-body").is_some() && top_of(rt, "Reading…").is_some()
    });
    rt.update(|s, _| {
        let refusal = NotReadable::from_code(
            Op::OccipitalTranscriptPage.name(),
            NotReadable::CODE,
            "denied",
        )
        .unwrap();
        s.data.refuse_chat_read(&session(step), refusal);
    });
    wait(&mut rt, "the refusal", |rt| {
        top_of(rt, NotReadable::WORDS).is_some()
    });
    let model = step
        .model
        .as_ref()
        .unwrap()
        .split_once('/')
        .map_or(step.model.as_ref().unwrap().as_str(), |(_, id)| id);
    assert!(top_of(&rt, "Token counts are unavailable for this chat.").is_some());
    assert!(top_of(&rt, model).is_some());
    assert!(top_of(&rt, "Reading…").is_none());
}

#[test]
fn the_seat_details_show_its_recorded_model_and_whole_session_tokens() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    let seat = select(&mut rt, &graph, seat);
    wait(&mut rt, "the side's session-facts placeholder", |rt| {
        rect_of(rt, "work-side-details-body").is_some() && top_of(rt, "Reading…").is_some()
    });
    rt.update(|s, _| {
        s.data
            .work_facts
            .apply(&session(seat), Ok(scene::seat_facts()))
    });
    wait(
        &mut rt,
        "the recorded session model and input tokens",
        |rt| top_of(rt, "gpt-6.1-sol").is_some() && top_of(rt, "19,282").is_some(),
    );
    assert!(top_of(&rt, "54,272").is_some());
    assert!(top_of(&rt, &session(seat).1).is_none());
}

#[test]
fn mint_has_no_details_button_even_after_a_seat_showed_the_side() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    select(&mut rt, &graph, seat);
    wait(&mut rt, "the seat's Details switch", |rt| {
        rect_of(rt, "work-details").is_some()
    });
    select(&mut rt, &graph, |node| node.label == "Mint");
    wait(&mut rt, "Mint's facts", |rt| {
        top_of(rt, "Mint").is_some() && rect_of(rt, &pane_key(READER_PANE)).is_none()
    });
    assert!(rect_of(&rt, "work-details").is_none());
    assert!(rect_of(&rt, "work-side").is_none());
    assert!(rt.state.work_side.open(), "the preference stays open");
}

#[test]
fn t_shows_steps_in_the_same_space_and_the_step_reader_keeps_the_chart_transcript() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    rt.update(|s, _| scene::pages(s, &graph));
    let selected = select(&mut rt, &graph, seat);
    wait(&mut rt, "Details", |rt| {
        rect_of(rt, "work-side-details-body").is_some()
    });
    let side = rect_of(&rt, "work-side").unwrap();
    let transcript = rect_of(&rt, SIDE).unwrap();
    let chart_with_side = chart(&rt);

    words_key(&mut rt, "t");
    let log = step_log::viewport(READER_PANE, &session(selected));
    wait(&mut rt, "the seat's step log", |rt| {
        rect_of(rt, &log).is_some()
    });
    assert!(rect_of(&rt, "work-side-details-body").is_none());
    assert_eq!(rect_of(&rt, "work-side").unwrap()[2], side[2]);

    let subject = held(&rt).session(&rt.state).unwrap().0.key().to_owned();
    assert!(rt.state.chats.contains_key(&subject));
    rt.update(|_, tx| tx.focus(pane_key(READER_PANE), false));
    press(&mut rt, Key::Down);
    press_return(&mut rt, false);
    wait(&mut rt, "the step reader", |rt| {
        matches!(*rt.state.windows.first().dialog, Some(Dialog::Step(_)))
    });
    rt.frame(0.);
    assert!(
        rt.state.chats.contains_key(&subject),
        "the step reader lost its transcript"
    );
    press(&mut rt, Key::Escape);
    wait(&mut rt, "the restored step log", |rt| {
        rect_of(rt, &log).is_some()
    });

    rt.update(|_, tx| tx.focus(map::CHART, false));
    words_key(&mut rt, "i");
    wait(&mut rt, "the closed side", |rt| {
        rect_of(rt, "work-side").is_none()
    });
    assert_eq!(rect_of(&rt, SIDE).unwrap()[2], transcript[2]);
    near(chart(&rt)[2], chart_with_side[2] + side[2]);
}

#[test]
fn the_open_chart_side_reads_only_the_picked_step() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    rt.update(|s, _| {
        s.data.work_calls = Some(Vec::new());
        s.work_side.set_open(false);
    });
    let first = session(select(&mut rt, &graph, seat));
    wait(&mut rt, "the closed switch", |rt| {
        rect_of(rt, "work-details").is_some()
    });
    assert!(rt.state.data.work_calls.as_ref().unwrap().is_empty());

    words_key(&mut rt, "i");
    wait(&mut rt, "the seat's first facts request", |rt| {
        !rt.state.data.work_calls.as_ref().unwrap().is_empty()
    });
    assert_eq!(
        rt.state.data.work_calls.as_ref().unwrap().as_slice(),
        [Read::Facts(first.clone())]
    );

    let mason = select(&mut rt, &graph, |node| node.kind == "execution");
    let second = session(mason);
    rt.update(|s, _| {
        // A lingering reader of the old session would ask again on its next poll.
        s.data.work_facts.forget(&first);
    });
    wait(&mut rt, "the mason's Details", |rt| {
        top_of(rt, "CONTEXT BREAKDOWN").is_some()
    });
    rt.frame(0.);
    let worker = Worker::from_step(mason).unwrap();
    assert_eq!(
        rt.state.data.work_calls.as_ref().unwrap().as_slice(),
        [
            Read::Facts(first),
            Read::Facts(second),
            Read::Breakdown(worker.context_session())
        ],
        "after the chart pick changed, only the newly selected session should be read",
    );
}

/// The element that holds the keyboard.
fn keyboard(rt: &Runtime<App>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|element| element.focused && !element.exiting)
        .and_then(|element| element.key)
}

// The Details side has no control below its facts or along a fact row, so a
// press there must do nothing: the dialog stays open and the keyboard stays
// where it was.
#[test]
fn a_press_on_the_details_side_off_its_controls_leaves_the_dialog_open() {
    let graph = scene::campaign();
    let (mut rt, _) = open_on(&graph, LARGE);
    let seat = select(&mut rt, &graph, seat);
    rt.update(|s, _| {
        s.data
            .work_facts
            .apply(&session(seat), Ok(scene::seat_facts()))
    });
    wait(&mut rt, "the seat's model row", |rt| {
        rect_of(rt, "work-side-Model").is_some()
    });
    let side = rect_of(&rt, "work-side").unwrap();
    let [x, y, w, h] = rect_of(&rt, crate::dialog::SURFACE).unwrap();
    assert!(
        side[0] >= x && side[1] >= y && side[0] + side[2] <= x + w && side[1] + side[3] <= y + h,
        "the side {side:?} lies outside the dialog {:?}",
        [x, y, w, h]
    );
    let held = keyboard(&rt);
    assert!(held.is_some(), "something in the dialog has the keyboard");
    let row = rect_of(&rt, "work-side-Model").unwrap();
    for (place, [x, y]) in [
        (
            "below the facts",
            [side[0] + side[2] / 2., side[1] + side[3] - 8.],
        ),
        (
            "on a fact row",
            [row[0] + row[2] / 2., row[1] + row[3] / 2.],
        ),
    ] {
        click(&mut rt, [x, y, 0., 0.]);
        assert!(
            matches!(*rt.state.windows.first().dialog, Some(Dialog::RunChart(_))),
            "a press {place} closed the run dialog"
        );
        assert_eq!(keyboard(&rt), held, "a press {place} moved the keyboard");
    }
}
