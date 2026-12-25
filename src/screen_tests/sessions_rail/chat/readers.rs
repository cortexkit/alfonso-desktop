//! What the panes beside a quick session's Chat read of it: Magic Context's
//! token breakdown and session row, each message's context state, and older
//! messages. Every request is captured on the session's own computer, whose
//! Magic Context answers from its recordings, and none goes anywhere else.

use alfonso_core::history::Shown as Reading;
use alfonso_core::step_log::{COUNTS_NOT_LOADED, OUTPUT_NOT_LOADED};
use alfonso_core::views::{Component, Extent, Node, column, row};
use alfonso_core::wire::transcript::Update;

use super::super::entry::history_back;
use super::super::isolation::listed_with_fonsos;
use super::panes::{elsewhere, take_chats_out};
use super::*;
use crate::dialog::Dialog;
use crate::source::quick_sessions::readers::session_of;
use crate::source::quick_sessions::recorders::asked as name_of;

const BREAKDOWN: &str = "session_data.read token_breakdown";
const META: &str = "session_data.read meta";
const STATES: &str = "context.states";
const PAGE: &str = "session.transcript_page";
/// The recorded chat's messages: the person's, and the reply to it.
const ASKED: &str = "g4a77f6d497a3e1d1.5";
pub(super) const REPLY: &str = "g4a77f6d497a3e1d1.6";
/// What Magic Context's refusal of a session served elsewhere reads as.
const REFUSED: &str = "Magic Context couldn\u{2019}t give the context.";

/// What Magic Context recorded as its answer `name`.
fn recorded(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/mc-app-read-samples-v41")
        .join(format!("{name}.json"));
    let sample: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    sample["response"].clone()
}

/// The recorded refusal of a session served under another name.
fn moved() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/mc-app-read-local-move-samples-v2/session-data-read-session-moved.json");
    let sample: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    sample["refusal"].clone()
}

/// The recorded state of a message in the conversation, for each message
/// `params` ask about.
fn states(params: &Value) -> Value {
    let mut reply = recorded("states");
    let one = reply["result"]["messages"][1].clone();
    let rows = params["message_ids"].as_array().unwrap().iter().map(|id| {
        let mut row = one.clone();
        row["message_id"] = id.clone();
        row
    });
    reply["result"]["messages"] = rows.collect();
    reply["result"]["compartments"] = json!([]);
    reply
}

/// The text of the section `params` name, as long as the recorded outline
/// says it is.
fn section(params: &Value) -> Value {
    let head = recorded("head");
    let message = head["result"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|message| message["slot"] == params["slot"])
        .unwrap();
    let section = &message["sections"][params["section"].as_u64().unwrap() as usize];
    let mut reply = recorded("head-section-text");
    reply["result"]["slot"] = params["slot"].clone();
    reply["result"]["section"] = params["section"].clone();
    reply["result"]["text"] = "a"
        .repeat(section["bytes"].as_u64().unwrap() as usize)
        .into();
    reply
}

/// What the session's runner has of its context: the system prompt and the
/// tools.
const PLAN: &str = "session.request_context";

/// Has the session's computer answer every reader from the recordings.
pub(in super::super) fn serve(a: &Recorder) {
    a.script.serve(BREAKDOWN, |_| {
        // The recorded chat's runner hadn't said what its tools cost, and a
        // part with no number isn't listed.
        let mut reply = recorded("token-breakdown");
        let parts = reply["result"]["row"]["parts"].as_array_mut().unwrap();
        let tools = parts.iter_mut().find(|p| p["part"] == "tool_definitions");
        tools.unwrap()["tokens"] = json!(900);
        reply
    });
    a.script.serve(META, |_| recorded("meta"));
    a.script.serve(STATES, states);
    a.script.serve("context.head", |_| recorded("head"));
    a.script.serve("context.head_section", section);
}

/// A pane of the page with `tabs`, the first shown.
pub(in super::super) fn tabbed(id: u64, tabs: &[Component]) -> Node {
    let mut pane = Node::pane(id, tabs[0]);
    if let Node::Pane { tabs: held, .. } = &mut pane {
        *held = tabs.to_vec();
    }
    pane
}

/// Panes for all a quick session can have: the Chat and the map as tabs of
/// one, and the others in a column beside it.
pub(in super::super) fn every_reader() -> Node {
    row(vec![
        (
            tabbed(40, &[Component::Chat, Component::ContextMap]),
            Extent::Fr(2.),
        ),
        (
            column(vec![
                (Node::pane(41, Component::Context), Extent::Px(48.)),
                (Node::pane(42, Component::Breakdown), Extent::Fr(1.)),
                (Node::pane(43, Component::StepLog), Extent::Fr(1.)),
            ]),
            Extent::Fr(1.),
        ),
    ])
}

/// Puts `body` in the page's one group.
pub(in super::super) fn arrange(rig: &mut Rig, body: Node) {
    rig.rt.update(move |s, _| {
        let id = s.view_of(FIRST).id.clone();
        s.edit_page(FIRST, &id, false, |page| {
            page.edit_root(|root| {
                let Node::Group { root, .. } = root else {
                    panic!("the page is one group");
                };
                **root = body.clone();
            });
            Some(())
        });
    });
    rig.frames(2);
}

/// Studio's session opened over a page whose group is `body`, its chat read
/// from the recorded page with `change` made to it.
pub(super) fn beside(body: Node, change: fn(&mut Value)) -> Chat {
    let (mut rig, a) = listed_with_fonsos();
    arrange(&mut rig, body);
    serve(&a);
    a.take_captured();
    queue_chat_with(&a, Runner::ModelRunner, Archive::ChatV2, change);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).expect("the row's chat shows");
    rig.until("the chat read, with its details", |rig| {
        rig.host().chats.details(&chat).is_some() && held(rig, &chat) > 0
    });
    rig.frames(3);
    Chat { rig, a, chat }
}

/// How many messages of `chat` the app holds.
fn held(rig: &Rig, chat: &QuickChatKey) -> usize {
    let transcript = rig.host().chats.transcripts.of(chat);
    transcript.map_or(0, |transcript| transcript.messages.len())
}

/// The pane of window 1's visit that has `component`, shown or behind
/// another tab.
pub(in super::super) fn pane_of(rt: &Runtime<App>, component: Component) -> u64 {
    let visit = visit(rt);
    let found = visit.panes().find(|pane| {
        visit.shows(*pane, component) || visit.tree().tabs_of(*pane).contains(&component)
    });
    found.unwrap_or_else(|| panic!("no pane has {component:?}"))
}

/// What Magic Context was asked over `recorder` since last looked, with the
/// params of each request. Anything of a page's transcript is told by its
/// method.
fn requests(recorder: &Recorder) -> Vec<(String, Value)> {
    recorder
        .take_captured()
        .into_iter()
        .filter(|got| got.kind == Kind::Call)
        .filter_map(|got| {
            let body: Value = serde_json::from_slice(&got.body).unwrap();
            let name = name_of(body["method"].as_str().unwrap(), &body["params"]);
            (got.module == "magic-context" || name == PAGE || name == PLAN)
                .then(|| (name, body["params"].clone()))
        })
        .collect()
}

/// [`requests`] by name, sorted: those of one poll go out together.
fn names(recorder: &Recorder) -> Vec<String> {
    let mut names: Vec<String> = requests(recorder)
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    names.sort();
    names
}

/// Polls until `count` requests went out over `recorder`, and gives their
/// names; nothing more comes for a while after.
#[track_caller]
fn until_asked(rig: &mut Rig, recorder: &Recorder, count: usize) -> Vec<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut seen = Vec::new();
    while seen.len() < count {
        assert!(
            std::time::Instant::now() < deadline,
            "only {seen:?} was asked"
        );
        rig.settle();
        seen.extend(names(recorder));
    }
    rig.settle();
    seen.extend(names(recorder));
    seen.sort();
    seen
}

/// Zooms the visit of window `which` to its pane with `component`, or back
/// out of it.
fn zoom(rig: &mut Rig, which: Option<&'static str>, component: Component) {
    rig.rt.update(move |s, _| {
        let which = s.windows.id_of(which);
        let visit = area::visit(s, which).unwrap();
        let at = visit.at();
        let pane = visit
            .panes()
            .find(|pane| visit.shows(*pane, component))
            .or(visit.zoomed())
            .unwrap();
        assert!(area::toggle_zoom(s, which, at, pane));
    });
    rig.frames(3);
}

/// Shows the same session in a second window.
fn also_in_w2(rig: &mut Rig) {
    rig.rt.update(|s, _| {
        s.open_test_window("w2");
        let w2 = s.windows.id(Some("w2")).unwrap();
        assert!(area::open_chat(s, w2, &row_key(A, "qs_a")));
    });
    rig.frames(3);
}

#[test]
fn each_pane_reads_what_it_draws_at_the_sessions_own_address() {
    let Chat { mut rig, a, chat } = beside(every_reader(), |_| {});
    until_drawn(&mut rig, "/ 99k");
    until_drawn(&mut rig, "Reasoning");
    // The Context strip and the Breakdown share one reading of what both
    // draw, and the map behind its tab reads nothing.
    let first = requests(&a);
    let mut names: Vec<&str> = first.iter().map(|(name, _)| name.as_str()).collect();
    names.retain(|name| *name != PAGE);
    names.sort();
    assert_eq!(names, [META, BREAKDOWN]);
    let session = json!({
        "harness": chat.harness(), "runner": chat.runner(), "session": chat.session(),
    });
    for (name, params) in first.iter().filter(|(name, _)| name != PAGE) {
        assert_eq!(params["session"], session, "{name}");
    }

    let map = pane_of(&rig.rt, Component::ContextMap);
    click_key(&mut rig.rt, &format!("tab-{map}-context map"));
    assert!(visit(&rig.rt).shows(map, Component::ContextMap));
    rig.until("the map drawn", |rig| {
        element(&rig.rt, &format!("context-map-{map}")).is_some()
    });
    let asked = requests(&a);
    assert_eq!(asked.len(), 1, "{asked:?}");
    assert_eq!(asked[0].0, STATES);
    assert_eq!(
        asked[0].1,
        json!({"session": session, "message_ids": [ASKED, REPLY]})
    );
    // At rest nothing more is asked, and nothing was kept where an
    // Alfonso's session of that name would be looked for.
    rig.settle();
    rig.settle();
    assert_eq!(requests(&a), []);
    let data = &rig.rt.state.data;
    assert!(data.breakdown(&session_of(&chat)).is_none());
    assert!(data.meta(&session_of(&chat)).is_none());
    assert!(data.transcript(&chat.pair()).is_none());
}

/// Hidden in one window and then in both, a section is let go of; shown
/// again on the same connection it is asked for at once, and the answer to
/// the first request, which comes after, is dropped. The chat itself is held
/// throughout.
#[test]
fn a_section_let_go_of_is_asked_for_again_and_the_late_answer_is_dropped() {
    let (mut rig, a) = listed_with_fonsos();
    arrange(&mut rig, every_reader());
    a.script
        .queue_altered(Archive::MagicContext, "token-breakdown", |reply| {
            for part in reply["result"]["row"]["parts"].as_array_mut().unwrap() {
                if part["part"] == "reasoning" {
                    part["tokens"] = 555_000.into();
                }
            }
        });
    serve(&a);
    a.take_captured();
    let late = a.hold_next(BREAKDOWN);
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
    click_row(&mut rig.rt, A, "qs_a");
    let first = until_asked(&mut rig, &a, 3);
    assert_eq!(first, [PAGE, META, BREAKDOWN]);
    also_in_w2(&mut rig);
    rig.settle();
    assert_eq!(names(&a), [""; 0], "the second window asked again");

    zoom(&mut rig, None, Component::Chat);
    rig.settle();
    zoom(&mut rig, Some("w2"), Component::Chat);
    rig.settle();
    assert_eq!(names(&a), [""; 0]);
    zoom(&mut rig, None, Component::Chat);
    let again = until_asked(&mut rig, &a, 2);
    assert_eq!(again, [META, BREAKDOWN]);
    until_drawn(&mut rig, "Reasoning");
    late.send(()).unwrap();
    rig.settle();
    assert!(!drawn_text(&rig.rt, "555k"), "the late answer was shown");
    assert_eq!(names(&a), [""; 0]);
}

/// What the watch said of the recorded chat, with `change` made to it.
fn watch_frame(change: impl FnOnce(&mut Value)) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/phone-reader-quick-session-v2/model-runner-03-watch-transcript-01.json");
    let mut frame: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    change(&mut frame);
    frame
}

/// The watch says [`watch_frame`] next.
fn watch_says(a: &Recorder, change: impl FnOnce(&mut Value)) {
    a.frame("session.transcript_watch", &watch_frame(change));
}

/// The watch adds message `at` of the recorded turn, with no word of its end.
fn stores(a: &Recorder, at: usize) {
    watch_says(a, |frame| {
        let turn = frame["newTurns"][at].clone();
        frame["newTurns"] = json!([turn]);
        frame.as_object_mut().unwrap().remove("turnEnds");
    });
}

/// The watch says message `id`, held already, ended its turn.
fn marks(a: &Recorder, id: &str) {
    watch_says(a, |frame| {
        frame["newTurns"] = json!([]);
        frame["turnEnds"] = json!([id]);
        frame["vouchedFromMessageId"] = ASKED.into();
    });
}

/// A turn that ends has each section in sight read once more: when its last
/// message is marked, not when that message or one before it is stored, nor
/// when the mark is said again. A turn that ends while a read is out waits
/// for that read, and several such turns ask once.
#[test]
fn a_turn_that_ends_reads_each_section_once_more() {
    let Chat { mut rig, a, chat } = beside(every_reader(), |page| {
        page["result"]["turnEnds"] = json!([REPLY]);
    });
    assert_eq!(until_asked(&mut rig, &a, 3), [PAGE, META, BREAKDOWN]);
    for at in [0, 1] {
        stores(&a, at);
    }
    rig.until("the turn stored", |rig| held(rig, &chat) == 4);
    rig.settle();
    assert_eq!(names(&a), [""; 0], "a message stored mid-turn asked");

    marks(&a, "g4a77f6d497a3e1d1.18");
    assert_eq!(until_asked(&mut rig, &a, 2), [META, BREAKDOWN]);
    marks(&a, "g4a77f6d497a3e1d1.18");
    rig.settle();
    assert_eq!(names(&a), [""; 0], "the same mark asked again");

    let out = a.hold_next(BREAKDOWN);
    for (at, id) in [(2, "g4a77f6d497a3e1d1.29"), (3, "g4a77f6d497a3e1d1.39")] {
        stores(&a, at);
        rig.settle();
        marks(&a, id);
        rig.settle();
    }
    // The breakdown's read is out, so its next waits. The row's own went and
    // came for each turn.
    assert_eq!(names(&a), [META, META, BREAKDOWN]);
    out.send(()).unwrap();
    assert_eq!(until_asked(&mut rig, &a, 1), [BREAKDOWN]);
}

/// Two windows show the session, so each section has a reader in both: a turn
/// that ends has it read once more between them, and once too while only one
/// of the windows has the panes in sight.
#[test]
fn a_turn_that_ends_is_read_once_between_two_windows() {
    let Chat { mut rig, a, chat } = beside(every_reader(), |page| {
        page["result"]["turnEnds"] = json!([REPLY]);
    });
    also_in_w2(&mut rig);
    assert_eq!(until_asked(&mut rig, &a, 3), [PAGE, META, BREAKDOWN]);
    for (at, id) in [(1, "g4a77f6d497a3e1d1.18"), (2, "g4a77f6d497a3e1d1.29")] {
        stores(&a, at);
        rig.until("the turn stored", |rig| held(rig, &chat) == at + 2);
        rig.settle();
        assert_eq!(names(&a), [""; 0], "a message stored mid-turn asked");
        marks(&a, id);
        assert_eq!(until_asked(&mut rig, &a, 2), [META, BREAKDOWN], "{id}");
        if at == 1 {
            zoom(&mut rig, None, Component::Chat);
        }
    }
}

/// While the row the session was opened from proves nothing, its panes keep
/// what they read and ask for nothing. Proved again, each section is read
/// once, however many turns ended meanwhile, and the next one that ends is
/// news again.
#[test]
fn a_turn_that_ended_while_the_session_was_not_read_adds_no_read() {
    let sections = |names: Vec<String>| -> Vec<String> {
        names.into_iter().filter(|name| name != PAGE).collect()
    };
    let Chat { mut rig, a, chat } = beside(every_reader(), |_| {});
    until_drawn(&mut rig, "Reasoning");
    until_asked(&mut rig, &a, 3);
    let named = identity(&rig.rt);
    // The chat goes on from what it holds: the answer says what came since.
    let since = watch_frame(|frame| {
        let turns = frame["newTurns"].as_array().unwrap()[..2].to_vec();
        frame["newTurns"] = turns.into();
        frame["turnEnds"] = json!(["g4a77f6d497a3e1d1.18"]);
    });
    a.script.queue_made(PAGE, json!({ "result": since }));
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
    a.end_watch();
    rig.until("the name marked", |rig| identity(&rig.rt) != named);
    rig.settle();
    assert_eq!(sections(names(&a)), [""; 0]);
    assert!(drawn_text(&rig.rt, "Reasoning"), "the last copy went");

    rig.until("the row proved again", |rig| identity(&rig.rt) == named);
    rig.until("the chat read again", |rig| held(rig, &chat) == 4);
    for _ in 0..3 {
        rig.settle();
    }
    assert_eq!(sections(names(&a)), [META, BREAKDOWN]);
    stores(&a, 2);
    rig.settle();
    marks(&a, "g4a77f6d497a3e1d1.29");
    assert_eq!(sections(until_asked(&mut rig, &a, 2)), [META, BREAKDOWN]);
}

/// More live messages than one read may name are read newest first, in as
/// many reads as they take. A refusal, or an answer that names none of the
/// messages asked about, ends it.
#[test]
fn a_map_reads_every_message_in_batches_and_stops_at_an_answer_that_adds_none() {
    fn many(page: &mut Value) {
        let one = page["result"]["messages"][1].clone();
        let rows = (1..=150).map(|at| {
            let mut row = one.clone();
            row["ordinal"] = at.into();
            row["messageId"] = match at {
                149 => ASKED.into(),
                150 => REPLY.into(),
                at => format!("m{at}").into(),
            };
            row
        });
        page["result"]["messages"] = rows.collect();
    }
    let map = || Node::pane(44, Component::ContextMap);
    let body = || {
        row(vec![
            (Node::pane(40, Component::Chat), Extent::Fr(1.)),
            (map(), Extent::Fr(1.)),
        ])
    };
    let asked = |a: &Recorder| -> Vec<Vec<String>> {
        requests(a)
            .into_iter()
            .filter(|(name, _)| name == STATES)
            .map(|(_, params)| serde_json::from_value(params["message_ids"].clone()).unwrap())
            .collect()
    };
    let Chat { mut rig, a, .. } = beside(body(), many);
    let mut batches = asked(&a);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while batches.len() < 2 && std::time::Instant::now() < deadline {
        rig.settle();
        batches.extend(asked(&a));
    }
    rig.settle();
    batches.extend(asked(&a));
    let sizes: Vec<usize> = batches.iter().map(Vec::len).collect();
    assert_eq!(sizes, [100, 50]);
    assert_eq!(
        (batches[0][99].as_str(), batches[1][0].as_str()),
        (REPLY, "m1")
    );

    for refused in [true, false] {
        let (mut rig, a) = listed_with_fonsos();
        arrange(&mut rig, body());
        if refused {
            a.script.queue_refusal(STATES, "store_unavailable");
        } else {
            a.script
                .queue_made(STATES, states(&json!({"message_ids": ["other"]})));
        }
        serve(&a);
        a.take_captured();
        queue_chat_with(&a, Runner::ModelRunner, Archive::ChatV2, many);
        let chat = {
            click_row(&mut rig.rt, A, "qs_a");
            shown(&rig).unwrap()
        };
        rig.until("the chat read", |rig| held(rig, &chat) > 0);
        for _ in 0..4 {
            rig.settle();
        }
        assert_eq!(asked(&a).len(), 1, "refused {refused}");
    }
}

/// Magic Context answers that the session is served under another name now.
/// That is a refusal here: nothing is asked of the other name, and nothing
/// the app knows of moved sessions or of which runner has which changes.
#[test]
fn a_session_said_to_have_moved_is_refused_and_never_followed() {
    let body = row(vec![
        (Node::pane(40, Component::Chat), Extent::Fr(1.)),
        (
            column(vec![
                (Node::pane(41, Component::Context), Extent::Fr(1.)),
                (Node::pane(42, Component::Breakdown), Extent::Fr(1.)),
                (Node::pane(44, Component::ContextMap), Extent::Fr(1.)),
            ]),
            Extent::Fr(1.),
        ),
    ]);
    let (mut rig, a) = listed_with_fonsos();
    arrange(&mut rig, body);
    for name in [META, BREAKDOWN, STATES] {
        a.script.queue_refused(name, moved());
    }
    serve(&a);
    a.take_captured();
    queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).unwrap();
    let known = |rig: &Rig| {
        let data = &rig.rt.state.data;
        assert_eq!(data.context_moves.take_changed().count(), 0);
        data.runners.context_ref(chat.pair())
    };
    let before = known(&rig);
    rig.until("the chat read", |rig| held(rig, &chat) > 0);
    for _ in 0..4 {
        rig.settle();
    }
    let asked = requests(&a);
    let mut names: Vec<&str> = asked
        .iter()
        .map(|(name, _)| name.as_str())
        .filter(|name| *name != PAGE)
        .collect();
    names.sort();
    assert_eq!(names, [STATES, META, BREAKDOWN]);
    for (name, params) in &asked {
        if name != PAGE {
            assert_eq!(params["session"], json!(session_of(&chat)), "{name}");
        }
    }
    let said = drawn_texts(&rig.rt);
    let refusals = said.iter().filter(|words| *words == REFUSED).count();
    assert!(refusals >= 2, "{said:?}");
    assert_eq!(known(&rig), before);
}

/// Presses the breakdown's part `kind` and gives the dialog's request names.
fn press_part(rig: &mut Rig, kind: &str) {
    let pane = pane_of(&rig.rt, Component::Breakdown);
    click_key(&mut rig.rt, &format!("breakdown-part-{pane}-{kind}"));
    assert!(matches!(
        &*rig.rt.state.windows.first().dialog,
        Some(Dialog::ContextPart(_))
    ));
}

fn escape(rig: &mut Rig) {
    rig.rt.key(KeyEvent {
        key: Key::Escape,
        mods: Mods::default(),
    });
    rig.frames(3);
}

#[test]
fn a_part_is_read_for_its_own_dialog_which_belongs_to_the_visit() {
    let Chat { mut rig, a, chat } = beside(every_reader(), |_| {});
    until_drawn(&mut rig, "Reasoning");
    until_asked(&mut rig, &a, 3);
    let places = rig.rt.state.place().dialogs.len();
    press_part(&mut rig, "history_summaries");
    rig.until("the part drawn", |rig| {
        element(&rig.rt, "context-part-summary").is_some()
            || element(&rig.rt, "context-part").is_some()
    });
    rig.settle();
    let asked = requests(&a);
    let ops: Vec<&str> = asked.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(ops[0], "context.head");
    assert!(ops.len() > 1);
    assert!(ops[1..].iter().all(|name| *name == "context.head_section"));
    for (name, params) in &asked {
        assert_eq!(params["session"], json!(session_of(&chat)), "{name}");
    }
    let s = &rig.rt.state;
    assert_eq!(
        s.place().dialogs.len(),
        places,
        "it is a step of the page's"
    );
    assert!(s.data.call_context.is_none());
    assert!(s.modal_transcript(FIRST).is_none(), "a chat is held for it");

    // Back closes it, and the next Back leaves the session; nothing opens it
    // again.
    history_back(&mut rig.rt);
    assert!(rig.rt.state.windows.first().dialog.is_none());
    assert_eq!(shown(&rig), Some(chat));
    history_back(&mut rig.rt);
    assert_eq!(shown(&rig), None);
    assert!(rig.rt.state.windows.first().dialog.is_none());
    rig.settle();
    assert_eq!(names(&a), [""; 0]);
}

/// The keys a page's panes have move through the session's, and Return opens
/// what they reached for this session, giving the keyboard back after.
#[test]
fn the_keys_of_each_pane_reach_its_rows_and_open_them() {
    let Chat { mut rig, a, .. } = beside(every_reader(), |_| {});
    until_drawn(&mut rig, "Reasoning");
    until_asked(&mut rig, &a, 3);
    let press = |rig: &mut Rig, key: Key| {
        rig.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        rig.frames(3);
    };
    for component in [Component::Breakdown, Component::StepLog] {
        let own = crate::holder::pane_key(pane_of(&rig.rt, component));
        super::super::focus(&mut rig.rt, &own);
        press(&mut rig, Key::End);
        press(&mut rig, Key::Enter);
        let dialog = &*rig.rt.state.windows.first().dialog;
        assert!(match component {
            Component::Breakdown => matches!(dialog, Some(Dialog::ContextPart(_))),
            _ => matches!(dialog, Some(Dialog::Step(_))),
        });
        press(&mut rig, Key::Escape);
        assert!(rig.rt.state.windows.first().dialog.is_none());
        let focus = super::super::focused(&rig.rt).unwrap_or_default();
        assert!(
            focus == own || focus.starts_with("step-log-head-"),
            "{focus}"
        );
    }
}

/// The system prompt and the tools, which the session's runner has, open like
/// every other part. They are asked for once, for this session, on its own
/// computer.
#[test]
fn the_system_prompt_and_the_tools_open_as_for_a_fonso() {
    let Chat { mut rig, a, chat } = beside(every_reader(), |_| {});
    a.script.serve(PLAN, |_| {
        serde_json::from_str(include_str!(
            "../../../../fixtures/phone-reader-request-context-v1/01-opencode2-in-force.json"
        ))
        .unwrap()
    });
    until_drawn(&mut rig, "Reasoning");
    until_asked(&mut rig, &a, 3);
    for kind in ["system_prompt", "tool_definitions"] {
        press_part(&mut rig, kind);
        rig.until("the part drawn", |rig| {
            element(&rig.rt, "context-part-summary").is_some()
        });
        rig.settle();
        let asked = requests(&a);
        let [(name, params)] = &asked[..] else {
            panic!("{kind}: {asked:?}");
        };
        assert_eq!(name, PLAN, "{kind}");
        assert_eq!(params["session"], json!(chat.session()), "{kind}");
        assert_eq!(params["harness"], json!(chat.harness()), "{kind}");
        escape(&mut rig);
        assert!(rig.rt.state.windows.first().dialog.is_none());
    }
}

/// Closed before its outline came, a part asks for none of its sections. The
/// same holds where another window's edit gives the session other panes: the
/// dialog closes with the ones it was opened from.
#[test]
fn a_part_closed_before_its_outline_comes_asks_for_nothing_more() {
    for by_edit in [false, true] {
        let Chat { mut rig, a, .. } = beside(every_reader(), |_| {});
        until_drawn(&mut rig, "Reasoning");
        until_asked(&mut rig, &a, 3);
        let head = a.hold_next("context.head");
        press_part(&mut rig, "history_summaries");
        assert_eq!(until_asked(&mut rig, &a, 1), ["context.head"]);
        if by_edit {
            elsewhere(&mut rig, take_chats_out);
        } else {
            escape(&mut rig);
        }
        assert!(rig.rt.state.windows.first().dialog.is_none());
        rig.settle();
        names(&a);
        head.send(()).unwrap();
        rig.settle();
        let after = names(&a);
        assert!(
            !after.iter().any(|name| name.starts_with("context.head")),
            "{after:?}"
        );
    }
}

/// A step opens on what the chat holds of it, and asks for nothing: what the
/// chat's copy leaves out is said not to be loaded. Its dialog keeps no
/// ordinary chat that happens to have the same harness and session.
#[test]
fn a_step_opens_on_the_held_copy_and_marks_what_it_lacks() {
    let Chat { mut rig, a, chat } = beside(every_reader(), |page| {
        let parts = page["result"]["messages"][1]["parts"]
            .as_array_mut()
            .unwrap();
        parts.push(json!({
            "type": "tool", "partIndex": 1, "partKey": "1", "tool": "bash", "callId": "c1",
            "arguments": "{\"command\":\"ls\"}", "status": "completed", "outputBytes": 21,
        }));
    });
    until_asked(&mut rig, &a, 3);
    let pane = pane_of(&rig.rt, Component::StepLog);
    click_key(&mut rig.rt, &format!("step-log-head-{pane}-{REPLY}"));
    let s = &rig.rt.state;
    assert!(matches!(&*s.windows.first().dialog, Some(Dialog::Step(_))));
    assert_eq!(crate::dialog::step::held_chats(s, FIRST).count(), 0);
    assert!(
        !s.place()
            .dialogs
            .iter()
            .any(|one| matches!(one, Reading::Step(_)))
    );
    let said = drawn_texts(&rig.rt);
    for words in [OUTPUT_NOT_LOADED, COUNTS_NOT_LOADED] {
        assert!(said.iter().any(|drawn| drawn == words), "{words}: {said:?}");
    }
    // The step before it is picked, and still nothing is asked for.
    rig.rt.key(KeyEvent {
        key: Key::Up,
        mods: Mods::default(),
    });
    rig.settle();
    assert_eq!(names(&a), [""; 0]);
    escape(&mut rig);
    assert!(rig.rt.state.windows.first().dialog.is_none());
    assert_eq!(shown(&rig), Some(chat));
}

/// The session's Step log is made from the pane of the page that has the
/// Fonso's. A step picked in the session's log leaves the step picked in the
/// Fonso's as it was, while the session is shown over the page and after
/// Back.
#[test]
fn a_step_picked_in_the_sessions_log_leaves_the_pages_own_pick() {
    use crate::views::NodeView as _;

    const LOG: u64 = 43;
    const OWN: &str = "fonso-step";
    let (mut rig, a) = listed_with_fonsos();
    arrange(&mut rig, every_reader());
    serve(&a);
    let root = &rig.rt.state.view_of(FIRST).root;
    let agent = root.pane_subject(LOG).unwrap().1.to_owned();
    let key = rig.rt.state.data.chat_of(&agent).expect("its chat");
    rig.until("the chat followed", |rig| {
        rig.rt.state.data.transcripts.followed(&key)
    });
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/phone-reader-quick-session-v1/model-runner-01-page.json");
    let mut page: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    page["result"]["messages"][1]["messageId"] = OWN.into();
    let page = serde_json::to_vec(&page).unwrap();
    let chat = key.clone();
    rig.rt.update(move |s, _| {
        let page = alfonso_core::wire::transcript::page(&page).unwrap();
        s.data.transcripts.apply_test(&chat, Update::Page(page));
    });
    let head = |pane: u64, step: &str| format!("step-log-head-{pane}-{step}");
    let picked = |rig: &Rig| {
        let log = &rig.rt.state.windows.first().panes.step_log;
        log.picked(LOG, &key).map(str::to_owned)
    };
    rig.until("the Fonso's steps drawn", |rig| {
        element(&rig.rt, &head(LOG, OWN)).is_some()
    });
    click_key(&mut rig.rt, &head(LOG, OWN));
    escape(&mut rig);
    assert_eq!(picked(&rig).as_deref(), Some(OWN));

    queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
    click_row(&mut rig.rt, A, "qs_a");
    let log = pane_of(&rig.rt, Component::StepLog);
    assert_ne!(log, LOG);
    rig.until("the session's steps drawn", |rig| {
        element(&rig.rt, &head(log, REPLY)).is_some()
    });
    assert!(element(&rig.rt, &head(LOG, OWN)).is_none());
    click_key(&mut rig.rt, &head(log, REPLY));
    assert!(matches!(
        &*rig.rt.state.windows.first().dialog,
        Some(Dialog::Step(_))
    ));
    escape(&mut rig);
    assert_eq!(picked(&rig).as_deref(), Some(OWN), "over the page");
    history_back(&mut rig.rt);
    rig.frames(3);
    assert_eq!(shown(&rig), None);
    assert_eq!(picked(&rig).as_deref(), Some(OWN), "after Back");
    assert!(element(&rig.rt, &head(LOG, OWN)).is_some());
    assert!(element(&rig.rt, &head(log, REPLY)).is_none());
}

/// The page before the first message is read for a pane in sight that wants
/// it. Out while the last such pane is hidden, it is dropped when it comes;
/// shown again, the pane asks for it at once. A hidden pane asks for none.
#[test]
fn an_older_page_is_dropped_with_its_last_pane_and_asked_for_again() {
    fn later(page: &mut Value) {
        for (at, row) in page["result"]["messages"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            row["ordinal"] = (at + 11).into();
        }
        page["result"]["reachedStart"] = false.into();
        page["result"]["nextBeforeOrdinal"] = 11.into();
    }
    fn earlier(page: &mut Value) {
        for (at, row) in page["result"]["messages"]
            .as_array_mut()
            .unwrap()
            .iter_mut()
            .enumerate()
        {
            row["ordinal"] = (at + 9).into();
            row["messageId"] = format!("older-{at}").into();
        }
    }
    let (mut rig, a) = listed_with_fonsos();
    arrange(&mut rig, every_reader());
    serve(&a);
    a.take_captured();
    a.answer_next(PAGE);
    let late = a.hold_next(PAGE);
    queue_chat_with(&a, Runner::ModelRunner, Archive::ChatV2, later);
    for _ in 0..2 {
        a.script
            .queue_altered(Archive::ChatV1, "model-runner-01-page", earlier);
    }
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(&rig).unwrap();
    rig.until("the chat read", |rig| held(rig, &chat) == 2);
    let pages = |a: &Recorder| -> Vec<Value> {
        requests(a)
            .into_iter()
            .filter(|(name, _)| name == PAGE)
            .map(|(_, params)| params)
            .collect()
    };
    rig.settle();
    let first = pages(&a);
    assert_eq!(first.len(), 2, "{first:?}");
    assert_eq!(first[1]["beforeOrdinal"], 11);

    // The Chat goes, and the Step log still waits for the page.
    zoom(&mut rig, None, Component::StepLog);
    rig.settle();
    assert!(
        rig.host()
            .chats
            .transcripts
            .of(&chat)
            .unwrap()
            .reading_older
    );
    zoom(&mut rig, None, Component::StepLog);
    zoom(&mut rig, None, Component::Breakdown);
    rig.settle();
    assert!(
        !rig.host()
            .chats
            .transcripts
            .of(&chat)
            .unwrap()
            .reading_older
    );
    assert_eq!(pages(&a), [Value::Null; 0], "a hidden pane asked");
    late.send(()).unwrap();
    rig.settle();
    assert_eq!(held(&rig, &chat), 2, "the late page was taken");

    zoom(&mut rig, None, Component::Breakdown);
    zoom(&mut rig, None, Component::StepLog);
    rig.until("the older page read", |rig| held(rig, &chat) == 4);
    assert_eq!(pages(&a).len(), 1);
}

/// An ordinary chat with the session's harness and id is refused by its own
/// runner, and is marked to be read again. The quick session's panes keep
/// what they show, and nothing more is asked for them.
#[test]
fn a_refusal_of_an_ordinary_chat_with_the_same_pair_reaches_no_quick_pane() {
    let Chat { mut rig, a, chat } = beside(every_reader(), |_| {});
    until_drawn(&mut rig, "Reasoning");
    until_asked(&mut rig, &a, 3);
    let pair = chat.pair();
    let session = session_of(&chat);
    rig.rt.update(move |s, _| {
        let ordinary = crate::shown::ShownBy::quiet(&mut s.data.transcripts);
        ordinary.apply_test(&pair, Update::Failed("not on this runner".into()));
        s.data.breakdowns.set_asked(&session);
        s.data
            .breakdowns
            .apply(&session, Err("not on this runner".into()));
        s.data.breakdowns.keep(|_| false);
    });
    for _ in 0..3 {
        rig.settle();
    }
    assert!(drawn_text(&rig.rt, "Reasoning"));
    assert!(!drawn_text(&rig.rt, "not on this runner"));
    assert_eq!(names(&a), [""; 0]);
}
