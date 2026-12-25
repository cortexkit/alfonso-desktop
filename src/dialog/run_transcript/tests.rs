//! Which run's transcript the detail of a Runs execution opens, and where:
//! the rules over constructed executions and step feeds, then the reader
//! as a window shows it over Spending Tracker's recorded worker, whose two
//! runs share one Model Runner session.

use alfonso_core::analytics::runs::live;
use alfonso_core::history::RunIdentity;
use alfonso_core::wire::decode;
use alfonso_core::wire::runs::v2::{Detail, Execution, RunnerKind};
use alfonso_core::wire::steps::{Event, Steps};
use alfonso_core::wire::transcript::{
    self, Before, Key, Message, Page, Part, Readable, Transcripts, Update,
};
use rune::runtime::ElementInfo;
use rune::{Key as Pressed, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};

use super::OPEN_KEY;
use super::offer::{self, Entry, Finding, Offer, Target, Unavailable};
use crate::dialog::Dialog;
use crate::dialog::run_detail::TRANSCRIPT_NOTE_KEY;
use crate::panes::analytics::runs_scenes::{self, MASON_RANGE, PAID_FIRST, detail_key};
use crate::screen_tests::{click, labelled, rect_of, settle, window_of};
use crate::source::runs_tab;
use crate::state::{App, FIRST};
use crate::views::Component;

mod reader;
mod recorded;
mod targeting;

/// The recorded worker's session, which both its runs use.
const SESSION: &str = "sample-job-session";
/// The worker's first run in the service's order.
const FIRST_RUN: &str = "sample-covered-run";
/// Its second.
const SECOND_RUN: &str = "sample-metered-run";
/// When the feed's steps were recorded: any moment, as long as they lie
/// within the day the feed keeps.
const AT: u64 = 1_792_880_000_000;

fn shared_chat() -> Key {
    ("broca".into(), SESSION.into())
}

/// One step of the feed as Spending Tracker sends it.
fn step(
    step_ref: &str,
    (program, session): (&str, &str),
    run_id: Option<&str>,
    message: Option<&str>,
    at: u64,
) -> Value {
    let mut row = json!({
        "cursor": step_ref,
        "harness": program,
        "source": "file",
        "step_ref": step_ref,
        "session": session,
        "occurred_at_ms": at,
        "prompt": 10,
        "verdict": "unknown",
        "prompt_dropped": false,
    });
    if let Some(run_id) = run_id {
        row["run_id"] = json!(run_id);
    }
    if let Some(message) = message {
        row["message_id"] = json!(message);
    }
    row
}

/// One finished read of the feed holding `rows`, as the follower applies it.
fn read(rows: &[Value]) -> Event {
    let reply = json!({"result": {"rows": rows, "through": "c9999"}});
    Event::Reply(decode(reply.to_string().as_bytes()).expect("a feed page"))
}

fn feed(rows: &[Value]) -> Steps {
    let mut steps = Steps::default();
    steps.apply(read(rows));
    steps
}

/// The worker's two runs in their session, each with its first message, a
/// later reply of the second run that is newer than both, and steps that
/// must never count: another program's in the same session with the same
/// run id, and one with no message.
fn shared_session() -> Vec<Value> {
    let chat = ("broca", SESSION);
    vec![
        // The feed lists them in no order: the newest comes first.
        step("s-4", chat, Some(SECOND_RUN), Some("m40"), AT + 4_000),
        step("s-2", chat, Some(SECOND_RUN), Some("m20"), AT + 2_000),
        step("s-1", chat, Some(FIRST_RUN), Some("m5"), AT + 1_000),
        step("s-0", chat, Some(SECOND_RUN), None, AT),
        step("s-p", ("pi", SESSION), Some(SECOND_RUN), Some("m1"), AT),
    ]
}

/// The recorded worker with `transcript` in place of its own.
fn execution(transcript: Option<Value>) -> Execution {
    let mut reply: Value = serde_json::from_slice(PAID_FIRST).expect("a recorded detail");
    let row = &mut reply["result"]["row"];
    match transcript {
        Some(transcript) => row["transcript"] = transcript,
        None => {
            row.as_object_mut().expect("a row").remove("transcript");
        }
    }
    serde_json::from_value(row.clone()).expect("an execution")
}

fn model_runner(run_id: &str, session: &str) -> Value {
    json!({"runner": "broca", "run_id": run_id, "session": session, "session_ref": session})
}

fn thalamus(run_id: &str, host_harness: Option<&str>, host_session: &str) -> Value {
    let mut locator = json!({
        "runner": "thalamus", "run_id": run_id, "host_session": host_session,
        "session_ref": "a-derived-reference",
    });
    if let Some(program) = host_harness {
        locator["host_harness"] = json!(program);
    }
    locator
}

fn runs(locators: &[Value]) -> Option<Value> {
    Some(json!({ "runs": locators }))
}

fn here(_: &Key) -> bool {
    false
}

/// What a window holds when all it has is this computer's step feed
/// `steps`: no current calls and no known chat of the execution's Alfonso.
fn feed_only(steps: &Steps) -> offer::Held<'_, impl Fn(&Key) -> bool> {
    offer::Held {
        steps,
        calls: &[],
        home: None,
        elsewhere: here,
    }
}

fn entries(offer: Offer) -> Vec<Entry> {
    match offer {
        Offer::Menu(entries) => entries,
        other => panic!("a menu of runs, not {other:?}"),
    }
}

fn message_of(entry: &Entry) -> Option<&str> {
    entry
        .run
        .as_ref()
        .ok()
        .map(|target| target.message.as_str())
}

#[test]
fn the_second_run_of_a_shared_session_starts_at_its_own_first_message() {
    let worker = execution(runs(&[
        model_runner(FIRST_RUN, SESSION),
        model_runner(SECOND_RUN, SESSION),
    ]));
    let menu = entries(offer::offer(&worker, &feed_only(&feed(&shared_session()))));
    let labels: Vec<&str> = menu.iter().map(|entry| entry.label.as_str()).collect();
    assert_eq!(
        labels,
        ["Run 1 \u{b7} Model Runner", "Run 2 \u{b7} Model Runner"],
        "in the service's order"
    );
    assert_eq!(message_of(&menu[0]), Some("m5"));
    // Not its newer reply m40, not the first run's m5, and not the message
    // another program's step in the same session names.
    assert_eq!(message_of(&menu[1]), Some("m20"));
    let second = menu[1].run.as_ref().unwrap();
    assert_eq!(second.chat, shared_chat());
    assert_eq!(second.identity, RunIdentity::Billed(SECOND_RUN.into()));
    assert_eq!(second.runner, RunnerKind::Broca);
    assert_eq!(second.execution, detail_key(PAID_FIRST));
}

#[test]
fn of_two_steps_recorded_at_once_the_lower_step_reference_comes_first() {
    let chat = ("broca", SESSION);
    let steps = feed(&[
        step("step-b", chat, Some(SECOND_RUN), Some("from-b"), AT),
        step("step-a", chat, Some(SECOND_RUN), Some("from-a"), AT),
        // An empty message id names no message.
        step("step-0", chat, Some(SECOND_RUN), Some(""), AT - 1),
    ]);
    assert_eq!(
        offer::anchor(&steps, &shared_chat(), SECOND_RUN).as_deref(),
        Some("from-a")
    );
    // Recorded earlier, a step wins whatever its reference.
    let steps = feed(&[
        step("step-b", chat, Some(SECOND_RUN), Some("from-b"), AT - 5),
        step("step-a", chat, Some(SECOND_RUN), Some("from-a"), AT),
    ]);
    assert_eq!(
        offer::anchor(&steps, &shared_chat(), SECOND_RUN).as_deref(),
        Some("from-b")
    );
}

#[test]
fn a_run_no_step_names_has_no_button_and_says_its_message_isnt_available() {
    let chat = ("broca", SESSION);
    // Steps of another run, of another session and of another program
    // never stand in for the run's own.
    let steps = feed(&[
        step("s-1", chat, Some(FIRST_RUN), Some("m5"), AT),
        step(
            "s-2",
            ("broca", "another-session"),
            Some(SECOND_RUN),
            Some("x"),
            AT,
        ),
        step("s-3", ("pi", SESSION), Some(SECOND_RUN), Some("y"), AT),
        step("s-4", chat, None, Some("z"), AT),
    ]);
    let one = execution(runs(&[model_runner(SECOND_RUN, SESSION)]));
    assert_eq!(
        offer::offer(&one, &feed_only(&steps)),
        Offer::Nothing(offer::NO_MESSAGE)
    );
    // Both runs without one say the reason they share.
    let both = execution(runs(&[
        model_runner(SECOND_RUN, SESSION),
        model_runner("a-run-never-recorded", SESSION),
    ]));
    assert_eq!(
        offer::offer(&both, &feed_only(&steps)),
        Offer::Nothing(offer::NO_MESSAGE)
    );
}

#[test]
fn reasons_that_differ_read_as_the_common_one_and_no_code_is_ever_said() {
    let steps = feed(&shared_session());
    // A Thalamus run without its hosting program, beside a run no step
    // names: two different reasons.
    let mixed = execution(runs(&[
        thalamus("pi-run", None, "pi-session"),
        model_runner("a-run-never-recorded", SESSION),
    ]));
    assert_eq!(
        offer::offer(&mixed, &feed_only(&steps)),
        Offer::Nothing(offer::ELSEWHERE)
    );
    // Beside a run that can be opened, each keeps its own reason in the
    // menu, disabled.
    let partly = execution(runs(&[
        thalamus("pi-run", None, "pi-session"),
        model_runner("a-run-never-recorded", SESSION),
        model_runner(SECOND_RUN, SESSION),
    ]));
    let menu = entries(offer::offer(&partly, &feed_only(&steps)));
    assert_eq!(menu[0].label, "Run 1 \u{b7} Thalamus");
    assert_eq!(menu[0].run, Err(Unavailable::Elsewhere));
    assert_eq!(menu[1].run, Err(Unavailable::NoMessage));
    assert_eq!(message_of(&menu[2]), Some("m20"));

    for (transcript, words) in [
        (Some(json!({"unavailable": "no_runs"})), offer::NO_RUNS),
        (
            Some(json!({"unavailable": "a_reason_this_app_doesnt_know"})),
            offer::ELSEWHERE,
        ),
        (Some(json!({"runs": []})), offer::ELSEWHERE),
        (None, offer::ELSEWHERE),
    ] {
        let offered = offer::offer(&execution(transcript), &feed_only(&steps));
        assert_eq!(offered, Offer::Nothing(words));
        assert!(!words.contains('_'), "no code is printed: {words}");
    }
}

#[test]
fn a_thalamus_run_is_read_only_from_its_hosting_programs_session() {
    let hosted = ("pi", "pi-session");
    let steps = feed(&[
        step("t-1", hosted, Some("pi-run"), Some("p1"), AT),
        // Steps under Thalamus's own name or under the derived turn id
        // never stand in for the hosting program's.
        step(
            "t-2",
            ("thalamus", "pi-session"),
            Some("pi-run"),
            Some("q"),
            AT - 9,
        ),
        step("t-3", hosted, Some("sample-pi-turn"), Some("r"), AT - 9),
    ]);
    let pi = execution(runs(&[thalamus("pi-run", Some("pi"), "pi-session")]));
    assert_eq!(
        offer::offer(&pi, &feed_only(&steps)),
        Offer::Nothing(offer::ELSEWHERE)
    );
    let mut bound = feed_only(&steps);
    bound.home = Some((("pi".into(), "pi-session".into()), false));
    let Offer::One(target) = offer::offer(&pi, &bound) else {
        panic!("one run to open");
    };
    assert_eq!(target.chat, ("pi".to_owned(), "pi-session".to_owned()));
    assert_eq!(target.message, "p1");
    assert_eq!(target.runner, RunnerKind::Thalamus);
    assert_eq!(target.name, "Pi");

    // Without its hosting program the run can't be read here, even though
    // the execution names Pi as the program it ran in and a step of the
    // same run is recorded under Pi.
    let mut reply: Value = serde_json::from_slice(PAID_FIRST).unwrap();
    let row = &mut reply["result"]["row"];
    row["transcript"] = thalamus("pi-run", None, "pi-session");
    row["runners"] = json!([{"runner": "thalamus", "harness": "pi"}]);
    let unhosted: Execution = serde_json::from_value(row.clone()).unwrap();
    assert_eq!(
        offer::offer(&unhosted, &bound),
        Offer::Nothing(offer::ELSEWHERE)
    );
}

#[test]
fn a_chat_this_app_reads_from_another_computer_is_never_this_computers() {
    let worker = execution(runs(&[model_runner(SECOND_RUN, SESSION)]));
    let elsewhere = |chat: &Key| *chat == shared_chat();
    let steps = feed(&shared_session());
    let held = offer::Held {
        steps: &steps,
        calls: &[],
        home: None,
        elsewhere,
    };
    assert_eq!(
        offer::offer(&worker, &held),
        Offer::Nothing(offer::ELSEWHERE)
    );
}

/// The release page's said message, as message `m{id}` saying
/// "Release update {id}".
fn message(id: u64) -> Message {
    let page = transcript::page(include_bytes!(
        "../../../fixtures/phone-reader-simple-v5/01-newest-page.json"
    ))
    .unwrap();
    let mut row = page
        .messages
        .into_iter()
        .find(|row| row.message_id == "m1707")
        .unwrap();
    row.parts.retain(|part| matches!(part, Part::Message(_)));
    row.message_id = format!("m{id}");
    row.ordinal = Some(id);
    row.created_at_ms = Some((id * 1000).try_into().unwrap());
    let Part::Message(say) = &mut row.parts[0] else {
        unreachable!()
    };
    say.call_key = Some(format!("ck_update_{id}"));
    say.text = words(id);
    row
}

fn words(id: u64) -> String {
    format!("Release update {id}")
}

/// A page of messages `m{from}` to `m{to}`; with `earlier`, more of the
/// chat comes before them.
fn page(from: u64, to: u64, earlier: bool) -> Page {
    let mut page = transcript::page(include_bytes!(
        "../../../fixtures/phone-reader/02-page-older.reply.json"
    ))
    .unwrap();
    page.messages = (from..=to).map(message).collect();
    page.before = earlier.then_some(Before::Ordinal(from));
    page
}

fn held(page: Page) -> Transcripts {
    let mut held = Transcripts::default();
    let key = shared_chat();
    held.apply_test(&key, Update::Readable(Readable::Ready));
    held.apply_test(&key, Update::Page(page));
    held
}

#[test]
fn the_search_for_a_message_reads_back_until_the_chats_start() {
    let key = shared_chat();
    assert_eq!(
        offer::finding(&Transcripts::default(), &key, "m20"),
        Finding::Wait,
        "nothing is held yet"
    );
    assert_eq!(
        offer::finding(&held(page(10, 60, true)), &key, "m20"),
        Finding::Held
    );
    assert_eq!(
        offer::finding(&held(page(30, 60, true)), &key, "m20"),
        Finding::ReadOlder,
        "the message may be earlier in the chat"
    );
    assert_eq!(
        offer::finding(&held(page(30, 60, false)), &key, "m20"),
        Finding::Missing,
        "the chat is held back to its start"
    );
}

// The reader as a window shows it.

const SIZE: (f32, f32) = (1280., 800.);

fn pane_id(rt: &Runtime<App>) -> u64 {
    rt.state
        .view_of(FIRST)
        .root
        .panes()
        .into_iter()
        .find(|(_, component)| *component == Component::Analytics)
        .expect("Analytics is shown")
        .0
}

fn press(rt: &mut Runtime<App>, key: Pressed) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 3);
}

/// The Runs tab listing the recorded worker and Mason job, with the
/// worker's detail open, answered, and the step feed holding `rows`.
fn worker_detail(rows: Vec<Value>) -> (Runtime<App>, u64) {
    let mut rt = window_of(SIZE);
    rt.update(move |s, _| {
        runs_scenes::recorded_runs(s, &[PAID_FIRST, MASON_RANGE]);
        s.data.steps.apply(read(&rows));
    });
    settle(&mut rt, 4);
    let pane = pane_id(&rt);
    rt.update(move |_, tx| tx.focus(crate::holder::pane_key(pane), false));
    settle(&mut rt, 2);
    let key = detail_key(PAID_FIRST);
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::edit(s, window, |runs| runs.select(key));
    });
    settle(&mut rt, 2);
    press(&mut rt, Pressed::Enter);
    let mut taken = Vec::new();
    rt.update(|s, _| taken = runs_tab::take_detail_reads(s));
    let (window, ticket, request) = taken.pop().expect("the detail is read");
    let reply = Detail::decode(PAID_FIRST, &request.key, request.range);
    rt.update(move |s, _| runs_tab::answer_detail(s, window, ticket, reply));
    settle(&mut rt, 3);
    assert!(matches!(
        &*rt.state.windows.get(FIRST).dialog,
        Some(Dialog::RunDetail(_))
    ));
    (rt, pane)
}

fn live_elements(rt: &Runtime<App>) -> Vec<ElementInfo> {
    rt.elements().into_iter().filter(|e| !e.exiting).collect()
}

fn shows(rt: &Runtime<App>, words: &str) -> bool {
    live_elements(rt)
        .iter()
        .any(|e| e.text.as_deref() == Some(words))
}

/// Whether `words` are drawn where the window shows them.
fn in_sight(rt: &Runtime<App>, words: &str) -> bool {
    live_elements(rt)
        .iter()
        .any(|e| e.text.as_deref() == Some(words) && e.visible[3] > 0.)
}

fn focused(rt: &Runtime<App>) -> Option<String> {
    live_elements(rt)
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

fn reader(rt: &Runtime<App>) -> Option<&super::Opened> {
    super::opened(&rt.state, FIRST)
}

fn detail_open(rt: &Runtime<App>) -> bool {
    crate::dialog::run_detail::opened(&rt.state, FIRST).is_some()
}

/// The transcripts the window reads for a reader, by chat.
fn read_chats(rt: &Runtime<App>) -> Vec<Key> {
    rt.state
        .shown_chats(FIRST)
        .into_iter()
        .filter(|(subject, _)| subject.is_run())
        .map(|(_, key)| key)
        .collect()
}

fn selected(rt: &Runtime<App>) -> Option<alfonso_core::wire::runs::v2::ExecutionKey> {
    runs_tab::window(&rt.state, rt.state.windows.first_id())
        .and_then(live::Window::listing)
        .and_then(|listing| listing.selected().cloned())
}

fn press_on(rt: &mut Runtime<App>, key: &str) {
    let rect = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is shown"));
    click(rt, rect);
    settle(rt, 3);
}

/// Opens the menu from Open transcript and picks the run labelled `label`.
fn pick(rt: &mut Runtime<App>, label: &str) {
    press_on(rt, OPEN_KEY);
    let rect = labelled(rt, label).unwrap_or_else(|| panic!("{label} is in the menu"));
    click(rt, rect);
    settle(rt, 3);
}

/// The worker's session as its reader holds it: `m1` to `m60`, from the
/// chat's start.
fn hold_session(rt: &mut Runtime<App>) {
    rt.update(|s, _| {
        let key = shared_chat();
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(page(1, 60, false)));
        });
    });
    for _ in 0..30 {
        rt.frame(1. / 60.);
    }
}

#[test]
fn a_two_turn_module_chat_keeps_each_input_and_each_answer_in_the_run_reader() {
    let rows = vec![
        step(
            "a",
            ("broca", SESSION),
            Some(FIRST_RUN),
            Some("answer1"),
            AT,
        ),
        step(
            "b",
            ("broca", SESSION),
            Some(SECOND_RUN),
            Some("answer2"),
            AT + 10_000,
        ),
    ];
    let (mut rt, _) = worker_detail(rows);
    pick(&mut rt, "Run 2 · Model Runner");
    let incoming = json!({"result":{"messages":[
        {"messageId":"instructions", "ordinal":1, "role":"system", "parts":[{"type":"text","text":"Keep only confirmed facts."}]},
        {"messageId":"prompt1", "ordinal":2, "role":"user", "sentBy":{"module":"magic-context"}, "parts":[{"type":"text","text":"List the confirmed facts."}]},
        {"messageId":"answer1", "ordinal":3, "role":"assistant", "parts":[{"type":"text","text":"The project is called Oak."}]},
        {"messageId":"prompt2", "ordinal":4, "role":"user", "sentBy":{"module":"magic-context"}, "parts":[{"type":"text","text":"Which facts are new?"}]},
        {"messageId":"answer2", "ordinal":5, "role":"assistant", "parts":[{"type":"text","text":"No new facts."}]}
    ]}});
    let replies = transcript::page(incoming.to_string().as_bytes()).unwrap();
    assert_eq!(replies.messages.len(), 5);
    rt.update(move |s, _| {
        let key = shared_chat();
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(replies));
            // A module prompt is a user row. The follow waits for the lookup
            // that says whether it also has a wake record before publishing it.
            let now = std::time::Instant::now();
            let asked = held.begin_wakes(&key, now).unwrap();
            assert_eq!(asked.message_ids, ["prompt1", "prompt2"]);
            held.apply_wakes(&key, &asked, Ok(Default::default()), now);
            assert_eq!(held.of(&key).unwrap().messages.len(), 5);
        });
    });
    for _ in 0..30 {
        rt.frame(1. / 60.);
        if in_sight(&rt, "No new facts.") {
            break;
        }
    }
    assert!(in_sight(&rt, "No new facts."));
    let opened = reader(&rt).unwrap();
    let chat = rt
        .state
        .chat_of(FIRST, super::PANE, &opened.subject)
        .unwrap();
    assert_eq!(opened.target.message, "answer2");
    assert_eq!(chat.messages_made_from(), 5);
    assert_eq!(
        ["instructions", "prompt1", "answer1", "prompt2", "answer2"]
            .map(|id| chat.row_for(id).is_some()),
        [true; 5]
    );
    // Both runs belong to one job. Its start time isn't the second run's
    // start, so the marker over the second prompt shows no time. Steps
    // selects that same prompt.
    use crate::panes::step_log::head_key;
    use alfonso_core::panes::work_side::{SELECTED_RUN, SideTab};
    assert_eq!(opened.paired.as_deref(), Some("prompt2"));
    assert_eq!(
        opened.found,
        super::Found::At(reader::row_of(&rt, "answer2"))
    );
    let prompt = reader::row_of(&rt, "prompt2");
    assert!(reader::line_over(&rt, SELECTED_RUN, &prompt));
    assert!(
        in_sight(&rt, "Which facts are new?"),
        "the prompt is in sight"
    );
    assert_eq!(reader::picked(&rt, None).as_deref(), Some("prompt2"));
    press(&mut rt, Pressed::Text("t".into()));
    assert_eq!(rt.state.work_side.tab, SideTab::Steps);
    assert!(reader::line_over(
        &rt,
        SELECTED_RUN,
        &head_key(super::PANE, "prompt2")
    ));
    // Each step names who sent it: the system, the module, the model.
    for sender in [
        "System",
        "Model",
        alfonso_core::module_names::label("magic-context"),
    ] {
        assert!(shows(&rt, sender), "a step from {sender}");
    }
    press(&mut rt, Pressed::Enter);
    assert_eq!(reader::step_on_top(&rt).as_deref(), Some("prompt2"));
    press(&mut rt, Pressed::Escape);
    assert!(reader(&rt).is_some());
    press(&mut rt, Pressed::Home);
    for _ in 0..60 {
        rt.frame(1. / 60.);
        if in_sight(&rt, "Keep only confirmed facts.") {
            break;
        }
    }
    for text in [
        "Keep only confirmed facts.",
        "List the confirmed facts.",
        "The project is called Oak.",
    ] {
        assert!(in_sight(&rt, text), "Home did not reveal {text}");
    }
}

#[test]
fn a_two_turn_plain_chat_keeps_each_input_and_each_answer_in_the_run_reader() {
    check_two_turns(false);
}

#[test]
fn a_fully_held_two_turn_module_chat_keeps_every_row_in_the_run_reader() {
    check_two_turns(true);
}

fn check_two_turns(module: bool) {
    let rows = vec![
        step(
            "a",
            ("broca", SESSION),
            Some(FIRST_RUN),
            Some("answer1"),
            AT,
        ),
        step(
            "b",
            ("broca", SESSION),
            Some(SECOND_RUN),
            Some("answer2"),
            AT + 10_000,
        ),
    ];
    let (mut rt, _) = worker_detail(rows);
    pick(&mut rt, "Run 2 · Model Runner");
    let incoming = json!({"result":{"messages":[
        {"messageId":"instructions", "ordinal":1, "role":"system", "parts":[{"type":"text","text":"Keep only confirmed facts."}]},
        {"messageId":"prompt1", "ordinal":2, "role":"user", "sentBy":{"module":"magic-context"}, "parts":[{"type":"text","text":"List the confirmed facts."}]},
        {"messageId":"answer1", "ordinal":3, "role":"assistant", "parts":[{"type":"text","text":"The project is called Oak."}]},
        {"messageId":"prompt2", "ordinal":4, "role":"user", "sentBy":{"module":"magic-context"}, "parts":[{"type":"text","text":"Which facts are new?"}]},
        {"messageId":"answer2", "ordinal":5, "role":"assistant", "parts":[{"type":"text","text":"No new facts."}]}
    ]}});
    let mut replies = transcript::page(incoming.to_string().as_bytes()).unwrap();
    if !module {
        for row in &mut replies.messages {
            row.marks.sent_by = None;
        }
    }
    assert_eq!(replies.messages.len(), 5);
    rt.update(move |s, _| {
        let key = shared_chat();
        // The held messages already identify their senders. Unlike a page
        // arriving over the wire, they need no check for inbox records.
        let mut chat = transcript::Transcript::default();
        chat.state = transcript::State::Live;
        chat.readable = Readable::Ready;
        chat.messages = replies.messages;
        s.data.transcripts.hold_for_test(key, chat);
    });
    settle(&mut rt, 10);
    let opened = reader(&rt).unwrap();
    let chat = rt
        .state
        .chat_of(FIRST, super::PANE, &opened.subject)
        .unwrap();
    assert_eq!(opened.target.message, "answer2");
    assert_eq!(chat.messages_made_from(), 5);
    assert_eq!(
        ["instructions", "prompt1", "answer1", "prompt2", "answer2"]
            .map(|id| chat.row_for(id).is_some()),
        [true; 5]
    );
    assert_eq!(opened.paired.as_deref(), Some("prompt2"));
}

#[test]
fn a_different_message_with_the_same_id_prefix_cannot_take_the_run_jump() {
    let (mut rt, _) = worker_detail(shared_session());
    pick(&mut rt, "Run 2 · Model Runner");
    let mut replies = page(1, 60, false);
    replies.messages[0].message_id = "m20:earlier".into();
    rt.update(move |s, _| {
        let key = shared_chat();
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(replies));
        });
    });
    settle(&mut rt, 10);
    assert_eq!(reader(&rt).unwrap().target.message, "m20");
    assert!(!in_sight(&rt, &words(1)), "the prefix match took the jump");
    assert!(
        in_sight(&rt, &words(20)),
        "the exact message was not reached"
    );
}

#[test]
fn an_absent_message_is_not_substituted_by_a_longer_id() {
    let (mut rt, _) = worker_detail(shared_session());
    pick(&mut rt, "Run 2 · Model Runner");
    let mut replies = page(1, 60, false);
    replies.messages[19].message_id = "m20:another".into();
    rt.update(move |s, _| {
        let key = shared_chat();
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(replies));
        });
    });
    settle(&mut rt, 10);
    assert!(shows(&rt, offer::NO_MESSAGE), "an unrelated reply stood in");
    assert!(!in_sight(&rt, &words(20)));
    assert!(!in_sight(&rt, &words(60)));
}

#[test]
fn locating_a_run_never_paints_the_end_of_the_chat_first() {
    let (mut rt, _) = worker_detail(shared_session());
    pick(&mut rt, "Run 2 · Model Runner");
    assert!(shows(&rt, offer::FINDING));
    rt.update(|s, _| {
        let key = shared_chat();
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(page(1, 60, false)));
        });
    });
    for frame in 0..30 {
        rt.frame(1. / 60.);
        assert!(
            !in_sight(&rt, &words(60)),
            "the newest reply is visible on frame {frame}"
        );
    }
    assert!(in_sight(&rt, &words(20)));
}

#[test]
fn window_back_and_forward_retrace_just_the_selected_run_and_its_detail() {
    let (mut rt, pane) = worker_detail(shared_session());
    let dates = rt.state.data.analytics.span;
    pick(&mut rt, "Run 2 · Model Runner");
    hold_session(&mut rt);
    assert!(in_sight(&rt, &words(20)));
    crate::screen_tests::go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none(), "Back did not leave the reader");
    assert!(detail_open(&rt));
    assert!(read_chats(&rt).is_empty());
    assert_eq!(focused(&rt).as_deref(), Some(OPEN_KEY));
    crate::screen_tests::go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert!(rt.state.windows.get(FIRST).dialog.is_none());
    assert_eq!(selected(&rt), Some(detail_key(PAID_FIRST)));
    assert_eq!(focused(&rt), Some(crate::holder::pane_key(pane)));
    assert_eq!(rt.state.data.analytics.span, dates);
    crate::screen_tests::go_in_history(&mut rt, true);
    settle(&mut rt, 3);
    assert!(detail_open(&rt));
    assert!(read_chats(&rt).is_empty());
    crate::screen_tests::go_in_history(&mut rt, true);
    settle(&mut rt, 6);
    assert_eq!(
        reader(&rt)
            .expect("Forward opens the same run")
            .target
            .identity,
        RunIdentity::Billed(SECOND_RUN.into())
    );
    assert!(in_sight(&rt, &words(20)));
    assert_eq!(rt.state.data.analytics.span, dates);
}

#[test]
fn losing_the_subject_forgets_both_readings_instead_of_reopening_them() {
    let (mut rt, _) = worker_detail(shared_session());
    pick(&mut rt, "Run 2 · Model Runner");
    assert!(
        rt.state.can_go(FIRST, false),
        "the reader must support Back"
    );
    let list = replaced_list();
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::notice_with_page(s, window, &list);
    });
    settle(&mut rt, 4);
    assert_eq!(selected(&rt), Some(detail_key(MASON_RANGE)));
    assert!(rt.state.windows.get(FIRST).dialog.is_none());
    assert!(!rt.state.can_go(FIRST, true));
    let initial = rt.state.view_of(FIRST).id.clone();
    if rt.state.can_go(FIRST, false) {
        crate::screen_tests::go_in_history(&mut rt, false);
        settle(&mut rt, 3);
        assert_ne!(
            rt.state.view_of(FIRST).id,
            initial,
            "Back repeated the vanished detail"
        );
        assert!(rt.state.windows.get(FIRST).dialog.is_none());
        assert!(read_chats(&rt).is_empty());
    }
}

#[test]
fn forward_never_reopens_a_retired_execution_or_takes_the_selection_instead() {
    let (mut rt, _) = worker_detail(shared_session());
    crate::screen_tests::go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert!(!detail_open(&rt), "Back closed the detail");
    // While the list shows, the worker is retired into the Mason job.
    let list = replaced_list();
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::notice_with_page(s, window, &list);
    });
    settle(&mut rt, 3);
    assert_eq!(selected(&rt), Some(detail_key(MASON_RANGE)));
    assert!(rt.state.can_go(FIRST, true), "the detail is ahead");
    crate::screen_tests::go_in_history(&mut rt, true);
    settle(&mut rt, 3);
    assert!(rt.state.windows.get(FIRST).dialog.is_none());
    assert_eq!(
        selected(&rt),
        Some(detail_key(MASON_RANGE)),
        "the selection stays"
    );
    let mut reads = Vec::new();
    rt.update(|s, _| reads = runs_tab::take_detail_reads(s));
    assert!(reads.is_empty(), "no detail is read for anything");
}

#[test]
fn the_menu_holds_history_and_forward_opens_no_run_the_feed_stopped_naming() {
    let (mut rt, _) = worker_detail(shared_session());
    press_on(&mut rt, OPEN_KEY);
    assert!(rt.state.windows.get(FIRST).menu.is_some());
    assert!(
        !rt.state.can_go(FIRST, false),
        "history waits while the menu is open"
    );
    let rect = labelled(&rt, "Run 2 \u{b7} Model Runner").expect("in the menu");
    click(&mut rt, rect);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_some());
    crate::screen_tests::go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none());
    // The feed starts over and holds only the first run's step.
    rt.update(|s, _| {
        s.data.steps.apply(Event::Restart);
        s.data.steps.apply(read(&[step(
            "s-1",
            ("broca", SESSION),
            Some(FIRST_RUN),
            Some("m5"),
            AT,
        )]));
    });
    settle(&mut rt, 2);
    assert!(rt.state.can_go(FIRST, true), "the reader is ahead");
    crate::screen_tests::go_in_history(&mut rt, true);
    settle(&mut rt, 3);
    assert!(
        reader(&rt).is_none(),
        "no reader for a run the feed no longer names"
    );
    assert!(detail_open(&rt));
    assert!(read_chats(&rt).is_empty());
}

#[test]
fn a_missing_forward_transcript_leaves_no_duplicate_detail_on_back() {
    let (mut rt, _) = worker_detail(shared_session());
    pick(&mut rt, "Run 2 · Model Runner");
    assert!(reader(&rt).is_some());
    crate::screen_tests::go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert!(detail_open(&rt));
    rt.update(|s, _| {
        s.data.steps.apply(Event::Restart);
        s.data.steps.apply(read(&[step(
            "s-1",
            ("broca", SESSION),
            Some(FIRST_RUN),
            Some("m5"),
            AT,
        )]));
    });
    settle(&mut rt, 2);
    assert!(rt.state.can_go(FIRST, true));
    crate::screen_tests::go_in_history(&mut rt, true);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none());
    assert!(detail_open(&rt));
    assert!(!rt.state.can_go(FIRST, true));
    assert!(rt.state.can_go(FIRST, false));
    crate::screen_tests::go_in_history(&mut rt, false);
    settle(&mut rt, 3);
    assert!(
        !detail_open(&rt),
        "Back repeated the detail after Forward found no run"
    );
    assert_eq!(selected(&rt), Some(detail_key(PAID_FIRST)));
    assert!(read_chats(&rt).is_empty());
}

#[test]
fn the_second_run_opens_at_its_own_message_though_a_newer_reply_follows() {
    let (mut rt, _) = worker_detail(shared_session());
    assert!(
        rect_of(&rt, OPEN_KEY).is_some(),
        "Open transcript is offered"
    );
    assert!(
        read_chats(&rt).is_empty(),
        "no transcript is read before it is opened"
    );
    press_on(&mut rt, OPEN_KEY);
    assert!(
        rt.state.windows.get(FIRST).menu.is_some(),
        "the menu of runs"
    );
    assert!(read_chats(&rt).is_empty(), "nor while the menu is open");

    let label = "Run 2 \u{b7} Model Runner";
    let rect = labelled(&rt, label).expect("the second run is in the menu");
    click(&mut rt, rect);
    settle(&mut rt, 3);
    let opened = reader(&rt).expect("the reader opened");
    assert_eq!(opened.target.message, "m20");
    assert_eq!(
        opened.target.identity,
        RunIdentity::Billed(SECOND_RUN.into())
    );
    assert_eq!(read_chats(&rt), [shared_chat()], "its chat is read now");
    assert!(shows(&rt, offer::TITLE));
    assert!(
        shows(&rt, offer::FINDING),
        "until the chat holds the message"
    );
    assert!(
        !in_sight(&rt, &words(60)),
        "never the chat's newest messages"
    );
    assert_eq!(selected(&rt), Some(detail_key(PAID_FIRST)));

    hold_session(&mut rt);
    assert!(!shows(&rt, offer::FINDING));
    assert!(
        matches!(reader(&rt).unwrap().found, super::Found::At(_)),
        "the row of the run's message was found"
    );
    assert!(in_sight(&rt, &words(20)), "the run's own first message");
    assert!(
        !in_sight(&rt, &words(60)),
        "the chat stays at the run, not at its newest reply"
    );
    assert_eq!(
        selected(&rt),
        Some(detail_key(PAID_FIRST)),
        "the selection stays"
    );
}

#[test]
fn escape_returns_from_the_reader_to_open_transcript_and_another_run_opens_at_its_own() {
    let (mut rt, pane) = worker_detail(shared_session());
    let title = rect_of(&rt, crate::dialog::run_detail::TITLE_KEY);
    pick(&mut rt, "Run 2 \u{b7} Model Runner");
    hold_session(&mut rt);
    assert!(in_sight(&rt, &words(20)));
    let second = reader(&rt).unwrap().subject.clone();

    press(&mut rt, Pressed::Escape);
    assert!(reader(&rt).is_none(), "Escape closes only the reader");
    assert!(detail_open(&rt), "the detail stays");
    assert_eq!(focused(&rt).as_deref(), Some(OPEN_KEY));
    assert_eq!(
        rect_of(&rt, crate::dialog::run_detail::TITLE_KEY),
        title,
        "the detail is where it was"
    );
    assert!(read_chats(&rt).is_empty(), "the chat is no longer read");

    // The first run of the same session opens at its own message, in a
    // reader of its own.
    pick(&mut rt, "Run 1 \u{b7} Model Runner");
    let first = reader(&rt).expect("the reader opened again");
    assert_eq!(first.target.message, "m5");
    assert!(first.subject != second, "each run has its own reader");
    hold_session(&mut rt);
    assert!(in_sight(&rt, &words(5)));
    assert!(!in_sight(&rt, &words(20)));

    press(&mut rt, Pressed::Escape);
    assert_eq!(focused(&rt).as_deref(), Some(OPEN_KEY));
    press(&mut rt, Pressed::Escape);
    assert!(!detail_open(&rt), "a second Escape closes the detail");
    assert_eq!(focused(&rt), Some(crate::holder::pane_key(pane)));
}

#[test]
fn a_chat_without_the_runs_message_says_so_with_close() {
    let (mut rt, _) = worker_detail(shared_session());
    pick(&mut rt, "Run 2 \u{b7} Model Runner");
    // The chat as held from its start, without the run's message.
    rt.update(|s, _| {
        let key = shared_chat();
        s.data.update_transcript(&key, |held| {
            held.apply_test(&key, Update::Readable(Readable::Ready));
            held.apply_test(&key, Update::Page(page(30, 60, false)));
        });
    });
    settle(&mut rt, 4);
    assert!(shows(&rt, offer::NO_MESSAGE));
    assert!(!in_sight(&rt, &words(60)), "no other message stands in");
    press_on(&mut rt, crate::dialog::CLOSE_BUTTON);
    assert!(reader(&rt).is_none());
    assert!(detail_open(&rt));
    assert_eq!(focused(&rt).as_deref(), Some(OPEN_KEY));
}

#[test]
fn without_a_message_for_any_run_the_detail_says_why_in_place_of_the_button() {
    // The feed names no message for either run.
    let (rt, _) = worker_detail(vec![step(
        "s-1",
        ("broca", SESSION),
        Some(FIRST_RUN),
        None,
        AT,
    )]);
    assert!(rect_of(&rt, OPEN_KEY).is_none());
    let note = live_elements(&rt)
        .into_iter()
        .find(|e| e.key.as_deref() == Some(TRANSCRIPT_NOTE_KEY))
        .expect("the reason is drawn");
    assert_eq!(note.text.as_deref(), Some(offer::NO_MESSAGE));
    assert!(read_chats(&rt).is_empty());
}

#[test]
fn a_run_the_feed_stops_naming_opens_nothing_and_keeps_the_selection() {
    let (mut rt, _) = worker_detail(shared_session());
    press_on(&mut rt, OPEN_KEY);
    let rect = labelled(&rt, "Run 2 \u{b7} Model Runner").expect("in the menu");
    // The feed starts over before the pick lands, and holds only the first
    // run's step.
    rt.update(|s, _| {
        s.data.steps.apply(Event::Restart);
        s.data.steps.apply(read(&[step(
            "s-1",
            ("broca", SESSION),
            Some(FIRST_RUN),
            Some("m5"),
            AT,
        )]));
    });
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none(), "nothing opened");
    assert!(read_chats(&rt).is_empty());
    assert!(detail_open(&rt));
    assert_eq!(selected(&rt), Some(detail_key(PAID_FIRST)));
}

/// A list page in which the recorded worker was retired into the Mason
/// job, whose row the page also holds.
fn replaced_list() -> Vec<u8> {
    let mut page: Value =
        serde_json::from_slice(&runs_scenes::recorded_list(&[MASON_RANGE])).unwrap();
    let from: Value = serde_json::from_slice(PAID_FIRST).unwrap();
    let into: Value = serde_json::from_slice(MASON_RANGE).unwrap();
    page["result"]["retired"] = json!([{
        "key": from["result"]["row"]["key"],
        "replaced_by": into["result"]["row"]["key"],
    }]);
    serde_json::to_vec(&page).unwrap()
}

#[test]
fn a_replacement_while_the_reader_finds_its_message_closes_reader_and_detail_together() {
    let (mut rt, pane) = worker_detail(shared_session());
    pick(&mut rt, "Run 2 \u{b7} Model Runner");
    assert!(shows(&rt, offer::FINDING));
    let list = replaced_list();
    rt.update(move |s, _| {
        let window = s.windows.first_id();
        runs_tab::notice_with_page(s, window, &list);
    });
    settle(&mut rt, 3);
    assert!(reader(&rt).is_none(), "the reader closed");
    assert!(!detail_open(&rt), "and the detail with it");
    assert!(rt.state.windows.get(FIRST).dialog.is_none());
    assert!(rt.state.windows.get(FIRST).covered_dialogs.is_empty());
    assert_eq!(selected(&rt), Some(detail_key(MASON_RANGE)));
    assert_eq!(focused(&rt), Some(crate::holder::pane_key(pane)));
    assert!(read_chats(&rt).is_empty());

    // The chat it was finding arrives late and opens nothing.
    hold_session(&mut rt);
    assert!(rt.state.windows.get(FIRST).dialog.is_none());
    assert!(!in_sight(&rt, &words(20)));
}

#[test]
fn a_target_names_the_same_run_whatever_message_the_feed_names_now() {
    let target = Target {
        execution: detail_key(PAID_FIRST),
        runner: RunnerKind::Broca,
        identity: RunIdentity::Billed(SECOND_RUN.into()),
        locator: Box::new(serde_json::from_value(model_runner(SECOND_RUN, SESSION)).unwrap()),
        chat: shared_chat(),
        message: "m20".into(),
        opening: offer::Opening::Reply,
        name: "Model Runner".into(),
    };
    let moved = Target {
        message: "m19".into(),
        ..target.clone()
    };
    assert!(target.same_run(&moved));
    let other = Target {
        execution: detail_key(MASON_RANGE),
        ..target.clone()
    };
    assert!(!target.same_run(&other), "another execution's run");
}
