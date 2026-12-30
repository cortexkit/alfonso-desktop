//! Replacing the link an Alfonso is read through stops its reads. A stopped
//! read never answers, so whatever marks it as under way must go with it: the
//! read would otherwise be waited for until the app restarts. What was read
//! stays in sight while the link goes to the same computer. Once another
//! computer holds the Alfonso, nothing read of it stays.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use alfonso_core::live_context::LookUp;
use alfonso_core::step_log::ExactRead;
use alfonso_core::wire::Link;
use alfonso_core::wire::cache_why::Version;
use alfonso_core::wire::context::SessionRef;
use alfonso_core::wire::map_states::{Holds, Revision};
use alfonso_core::wire::steps::history;
use alfonso_core::wire::transcript::Key;
use serde_json::json;

use super::fake::Recorder;
use super::tests::{WORKSHOP, WORKSHOP_BOX, elsewhere};
use super::*;
use crate::source::connection::testing::LinkControl;

/// Every file that starts reads a replaced link stops, with how many calls of
/// [`Live::spawn_reached`] and [`Live::close_with`] it makes.
///
/// A new one belongs here once [`Data::read_alfonso_over`] drops what marks the
/// read as under way, [`Data::forget_alfonso`] forgets all it brought, and
/// [`waits`] and [`holds`] have a line for it. A read whose mark is held
/// by a dialog starts again, or closes the dialog, as its link changes; those
/// are named in [`HELD_BY_DIALOGS`].
const STARTS: [(&str, usize); 16] = [
    ("agent_dialogs/details.rs", 3),
    ("agent_dialogs/persona_config.rs", 2),
    ("agent_dialogs/persona_config/paired.rs", 1),
    ("agent_dialogs/plan_change.rs", 1),
    ("agent_dialogs/switch.rs", 1),
    ("agent_reads.rs", 6),
    ("cache_history.rs", 2),
    ("cache_reads.rs", 1),
    ("call_words.rs", 1),
    ("chat_files.rs", 2),
    ("context_reads.rs", 4),
    ("exact_reads.rs", 2),
    ("map_reads.rs", 4),
    ("source.rs", 2),
    ("work_reads.rs", 1),
    ("reach.rs", 1),
];

/// Reads marked in a dialog or a window, each with what starts it again.
const HELD_BY_DIALOGS: [(&str, &str); 3] = [
    ("agent_dialogs/details.rs", "Details asks again (rebound)"),
    ("agent_dialogs/plan_change.rs", "the dialog closes (left)"),
    (
        "source.rs",
        "a closed ask is due again (ask_dialog::read_due)",
    ),
];

fn count(dir: &Path, root: &Path, found: &mut BTreeMap<String, usize>) {
    for entry in fs::read_dir(dir).expect("source directory") {
        let path = entry.expect("source entry").path();
        let name = path
            .strip_prefix(root)
            .unwrap()
            .to_str()
            .unwrap()
            .replace('\\', "/");
        if path.is_dir() {
            count(&path, root, found);
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") && !name.contains("tests/") {
            let text = fs::read_to_string(&path).expect("Rust source");
            // This file names the two calls without making any.
            let calls = [".spawn_reached(", ".close_with("]
                .iter()
                .map(|call| text.matches(call).count())
                .sum::<usize>();
            if calls > 0 && name != "reach/cut_off_reads.rs" {
                found.insert(name, calls);
            }
        }
    }
}

#[test]
fn every_read_a_replaced_link_stops_is_known_here() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let root = src.join("source");
    let mut found = BTreeMap::new();
    count(&root, &root, &mut found);
    let main = fs::read_to_string(src.join("source.rs")).expect("Rust source");
    found.insert(
        "source.rs".into(),
        main.matches(".spawn_reached(").count() + main.matches(".close_with(").count(),
    );
    let known: BTreeMap<String, usize> = STARTS
        .iter()
        .map(|(file, calls)| ((*file).to_owned(), *calls))
        .collect();
    assert_eq!(
        found, known,
        "a read that a replaced link stops was added or removed: see STARTS"
    );
    for (file, _) in HELD_BY_DIALOGS {
        assert!(known.contains_key(file), "{file}");
    }
}

fn key(agent: &str) -> Key {
    ("broca".into(), format!("ses_{agent}"))
}

fn session(agent: &str) -> SessionRef {
    SessionRef {
        harness: "broca".into(),
        runner: "broca".into(),
        session: format!("ses_{agent}"),
    }
}

/// The stored messages of a chat, for what reads something of each.
fn messages(names: &[String]) -> Holds<'_> {
    Holds {
        names,
        revision: Revision::Rows(1),
        older: false,
    }
}

fn names() -> Vec<String> {
    vec!["m1".to_owned()]
}

/// Starts one read of each kind for `agent`, as the app marks it.
fn begin_all(data: &mut Data, agent: &str) {
    let (key, session, now) = (key(agent), session(agent), Instant::now());
    let names = names();
    let row = json!({
        "messageId": "m1", "ordinal": 7, "role": "assistant",
        "parts": [{"type": "tool", "tool": "ask", "callKey": "ck", "arguments": "{}"}],
    });
    data.hold_chat_page(&key, &json!({"messages": [row]}));
    data.ask_calls.begin_ending(&key, &format!("ask_{agent}"));
    data.exact_steps
        .set(key.clone(), "m1".into(), ExactRead::Reading);
    data.cache_why.begin(&session, &[7]);
    data.work_facts.begin(&key, 1, now);
    data.call_words.begin_for_test(&key);
    data.runners.apply_lookup(
        &key,
        LookUp::Fallback {
            lost_watch: false,
            ask: true,
        },
        now,
    );
    data.breakdowns.set_asked(&session);
    data.metas.set_asked(&session);
    data.summarizers.set_asked(&session);
    data.work_breakdowns.set_asked(&session);
    let states = data
        .map_overlays
        .states_request(&session, messages(&names))
        .unwrap();
    data.map_overlays.begin_states(&states);
    data.map_states.acquire(&session);
    let map = data
        .map_states
        .request(&session, messages(&names), now)
        .unwrap();
    data.map_states.begin(&map, now);
    data.stored_steps
        .begin(agent.into(), stored(agent))
        .expect("the stored steps are due");
    data.stored_steps
        .begin_compact(agent.into(), stored(agent), false)
        .expect("the short bars are due");
    data.boards.ask(agent, 5).expect("the board is due");
    data.details.ask(agent, 5).expect("the details are due");
    data.details.begin_more(agent, None);
    data.details.begin_asks_more(agent);
    data.sessions.agent(agent).watch.receiver();
    data.moves.follow_for_test(agent);
    data.configurations.set(agent, Err("refused".into()));
    data.configurations.begin_for_test(agent);
    data.chat_thumbs.reading(&format!("digest_{agent}"));
}

fn stored(agent: &str) -> history::Session {
    history::Session {
        harness: "broca".into(),
        session: format!("ses_{agent}"),
    }
}

/// The reads of `agent` that are still waited for: each is one the app won't
/// ask for again before it answers.
fn waits(data: &mut Data, agent: &str) -> Vec<&'static str> {
    let (key, session, now) = (key(agent), session(agent), Instant::now());
    // By then a lookup that isn't under way is due.
    let later = now + Duration::from_secs(120);
    let looks_up = data.runners.look_up(&key, None, true, later);
    let watch = &data.sessions.agent(agent).watch;
    let watched = !watch.needs_receiver();
    let older = data.details.older(agent, None);
    let asks = data.details.older_asks(agent);
    [
        (
            "how an ask ended",
            !data.ask_calls.ending_due(&format!("ask_{agent}"), now),
        ),
        (
            "a whole step",
            matches!(data.exact_steps.of(&key, "m1"), Some(ExactRead::Reading)),
        ),
        (
            "cache reasons",
            data.cache_why.of(&session, 7) == Some(&Version::InFlight),
        ),
        (
            "a session's facts",
            !data.work_facts.due(&key, 1, false, now),
        ),
        ("words of a call", data.call_words.waits(&key)),
        (
            "the runner",
            !matches!(looks_up, Some(LookUp::Fallback { ask: true, .. })),
        ),
        ("breakdown", data.breakdowns.asked(&session)),
        ("meta", data.metas.asked(&session)),
        ("summarizer", data.summarizers.asked(&session)),
        ("work breakdown", data.work_breakdowns.asked(&session)),
        ("stored steps", !data.stored_steps.due(agent)),
        ("short bars", data.stored_steps.compact_waits(agent)),
        ("board", !data.boards.wants(agent, 5)),
        ("details", !data.details.wants(agent, 5)),
        ("older work", older.is_some_and(|older| older.reading)),
        ("older closed asks", asks.is_some_and(|older| older.reading)),
        ("sessions", watched),
        ("what it is made of", data.configurations.waits(agent)),
        (
            "a thumbnail",
            !data.chat_thumbs.due(&format!("digest_{agent}"), now),
        ),
        // Asked last: both note what they were asked about.
        (
            "overlays of the map",
            data.map_overlays
                .states_request(&session, messages(&names()))
                .is_none(),
        ),
        (
            "states of the map",
            data.map_states
                .request(&session, messages(&names()), now)
                .is_none(),
        ),
    ]
    .into_iter()
    .filter_map(|(read, waited)| waited.then_some(read))
    .collect()
}

/// What is held of `agent`, read or being read.
fn holds(data: &mut Data, agent: &str) -> Vec<&'static str> {
    let (key, session, now) = (key(agent), session(agent), Instant::now());
    [
        (
            "how an ask ended",
            !data.ask_calls.ending_due(&format!("ask_{agent}"), now),
        ),
        (
            "a whole step",
            matches!(data.exact_steps.of(&key, "m1"), Some(ExactRead::Reading)),
        ),
        (
            "cache reasons",
            data.cache_why.of(&session, 7) == Some(&Version::InFlight),
        ),
        ("a session's facts", data.work_facts.holds(&key)),
        ("words of a call", data.call_words.holds(&key)),
        ("the runner", data.runners.holds(&key)),
        ("breakdown", data.breakdowns.asked(&session)),
        ("meta", data.metas.asked(&session)),
        ("summarizer", data.summarizers.asked(&session)),
        ("work breakdown", data.work_breakdowns.asked(&session)),
        (
            "overlays of the map",
            data.map_overlays.sessions().any(|held| *held == session),
        ),
        (
            "states of the map",
            data.map_states
                .request(&session, messages(&names()), now)
                .is_none(),
        ),
        ("stored steps", data.stored_steps.of_agent(agent)),
        ("board", !data.boards.wants(agent, 5)),
        ("details", !data.details.wants(agent, 5)),
        (
            "older work",
            data.details
                .older(agent, None)
                .is_some_and(|older| older.reading),
        ),
        (
            "older closed asks",
            data.details
                .older_asks(agent)
                .is_some_and(|older| older.reading),
        ),
        ("sessions", data.sessions.holds(agent)),
        ("move to another harness", data.moves.follows(agent)),
        ("what it is made of", data.configurations.holds(agent)),
        (
            "a thumbnail",
            !data.chat_thumbs.due(&format!("digest_{agent}"), now),
        ),
    ]
    .into_iter()
    .filter_map(|(read, marked)| marked.then_some(read))
    .collect()
}

fn at_home(data: &mut Data, agent: &str, session: &str) {
    data.residences.rows.insert(
        agent.into(),
        serde_json::from_value(json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": "broca", "session": session, "state": "active"},
        }))
        .unwrap(),
    );
}

/// The planner and the scout, the planner on the paired workshop, over
/// `link`.
fn planner_on(data: &mut Data, link: &Arc<Recorder>) {
    data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX)],
        [(WORKSHOP.into(), Some(link.link()))],
    );
    data.places.by_agent.insert(
        "planner".into(),
        elsewhere("planner", WORKSHOP_BOX, "Workshop"),
    );
}

fn two() -> Data {
    let mut data = Data::new(Link::Connecting);
    for agent in ["planner", "scout"] {
        at_home(&mut data, agent, &key(agent).1);
        data.runners
            .answered(key(agent), Ok(None), None, Instant::now());
    }
    data
}

/// How many reads [`waits`] and how many holdings [`holds`] know of.
const WAITS: usize = 21;
const HOLDINGS: usize = 21;

/// The planner read from the workshop, with every read of it and of the scout
/// under way.
fn all_under_way() -> (Live, LinkControl, Data) {
    let (mut live, link) = LinkControl::start();
    let mut data = two();
    planner_on(&mut data, &Recorder::new());
    live.rebind(&mut data);
    assert_eq!(data.away("planner"), Some(Away::Paired));
    for agent in ["planner", "scout"] {
        begin_all(&mut data, agent);
        assert_eq!(holds(&mut data, agent).len(), HOLDINGS, "{agent}");
        let waited = waits(&mut data, agent);
        assert_eq!(waited.len(), WAITS, "{agent}: {waited:?}");
    }
    (live, link, data)
}

/// Everything but a thumbnail, which is held by its picture for every chat,
/// stays with the Alfonso whose link stayed.
fn assert_scout_waits(data: &mut Data) {
    let scouts = waits(data, "scout");
    assert_eq!(scouts.len(), WAITS - 1, "{scouts:?}");
    assert!(!scouts.contains(&"a thumbnail"));
}

/// What was read stays, whether the new link came at once or after a while
/// without one.
#[test]
fn a_replaced_link_leaves_no_read_marked_as_under_way() {
    for lost_first in [false, true] {
        let (mut live, _link, mut data) = all_under_way();
        if lost_first {
            data.links
                .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.into(), None)]);
            assert!(live.rebind(&mut data), "the link was lost");
            assert_eq!(data.away("planner"), Some(Away::Waiting));
        }
        planner_on(&mut data, &Recorder::new());
        assert!(live.rebind(&mut data), "the link was replaced");
        assert_eq!(waits(&mut data, "planner"), Vec::<&str>::new());
        assert_scout_waits(&mut data);

        assert!(data.held_chat_list(&key("planner")).is_some());
        assert!(data.configurations.of("planner").is_some());
        assert!(data.details.older("planner", None).is_some());
        assert!(data.moves.follows("planner"));
        assert!(data.runners.context_ref(key("planner")).is_some());
    }
}

/// Nothing read of an Alfonso stays once another computer holds it, but for the rows
/// of its chat: they stand until that computer has answered with its own list.
#[test]
fn an_alfonso_on_another_computer_keeps_nothing_read_before() {
    let (mut live, _link, mut data) = all_under_way();
    const SHED_BOX: &str = "5ed05ed05ed05ed05ed05ed05ed05ed0";
    data.links.stand_in(
        &[(WORKSHOP, WORKSHOP_BOX), ("shed", SHED_BOX)],
        [
            (WORKSHOP.into(), Some(Recorder::new().link())),
            ("shed".into(), Some(Recorder::new().link())),
        ],
    );
    data.places
        .by_agent
        .insert("planner".into(), elsewhere("planner", SHED_BOX, "Shed"));
    assert!(live.rebind(&mut data), "another computer holds it");
    assert_eq!(data.away("planner"), Some(Away::Paired));
    assert_eq!(holds(&mut data, "planner"), Vec::<&str>::new());
    assert_scout_waits(&mut data);
}

/// Replacing an Alfonso's link stops the reads of the chat it was last known
/// to have, even when it has another chat by then.
#[test]
fn a_chat_left_as_the_link_is_replaced_keeps_no_mark_either() {
    for lost_first in [false, true] {
        chat_left(lost_first);
    }
}

fn chat_left(lost_first: bool) {
    let (mut live, _link) = LinkControl::start();
    let mut data = two();
    planner_on(&mut data, &Recorder::new());
    live.rebind(&mut data);
    let left = key("planner");
    data.exact_steps
        .set(left.clone(), "m1".into(), ExactRead::Reading);
    data.cache_why.begin(&session("planner"), &[7]);

    if lost_first {
        data.links
            .stand_in(&[(WORKSHOP, WORKSHOP_BOX)], [(WORKSHOP.into(), None)]);
        assert!(live.rebind(&mut data), "the link was lost");
    }
    at_home(&mut data, "planner", "ses_next");
    if lost_first {
        live.rebind(&mut data);
    }
    planner_on(&mut data, &Recorder::new());
    assert!(live.rebind(&mut data));
    assert!(data.exact_steps.of(&left, "m1").is_none());
    assert_eq!(data.cache_why.of(&session("planner"), 7), None);
}
