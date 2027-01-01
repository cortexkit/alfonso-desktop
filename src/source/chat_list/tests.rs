//! The feed against a scripted Chat Views: a recorder stands in for this
//! computer and another for each paired one, and what they were asked is what
//! the tests count.

use std::sync::Arc;
use std::time::Instant;

use alfonso_chat::list::sample::Sample;
use alfonso_chat::list::shared::View;
use alfonso_core::log;
use alfonso_core::wire::Link;
use alfonso_core::wire::conn::PairedError;
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;
use tokio::sync::mpsc::UnboundedSender;

use super::*;
use crate::chat::files::Files;
use crate::source::connection::connection_changed;
use crate::source::connection::testing::LinkControl;
use crate::source::reach::fake::{Asked, Recorder};
use crate::source::reach::tests::{WORKSHOP, WORKSHOP_BOX, elsewhere};

mod reading_earlier;

const WATCH: &str = "session.chat_watch";
const READ: &str = "session.chat_read";
const PANE: Screen = Screen(1);

#[test]
fn an_empty_watch_covers_the_end_where_the_first_message_will_arrive() {
    use alfonso_chat::list::{follow::What, shared::Stretch};
    let sample = Sample::of_page(&json!({"messages":[]}));
    for view in [View::Simple, View::Full] {
        let answer = served(
            &sample.opening(),
            &What::Watch {
                view,
                entries: 30,
                after: None,
            },
        );
        assert_eq!(answer.view, view);
        assert_eq!(answer.stretches, [Stretch::new(None, None)]);
    }
}

fn key(session: &str) -> Key {
    ("broca".into(), session.into())
}

fn sees(view: View) -> Sees {
    Sees {
        view,
        at_end: true,
        between: None,
    }
}

fn shown(screen: Screen, session: &str) -> (Screen, Key, Sees) {
    (screen, key(session), sees(View::Full))
}

/// An entry that says `words`, at `place`, in version `rev`.
fn entry(rev: u64, place: &str, words: &str) -> Value {
    json!({
        "id": format!("m{place}"), "rev": rev, "kind": "passage", "place": place,
        "simple": true, "message": format!("m{place}"), "content": {"text": words},
    })
}

/// The chat's own state: whether its Fonso works.
fn state(rev: u64, working: bool) -> Value {
    json!({
        "id": "chat", "rev": rev, "kind": "chat", "place": "~", "simple": true,
        "content": {"activity": {"state": if working { "busy" } else { "idle" }}},
    })
}

/// An answer that says everything from `from` to the chat's end.
fn answer(as_of: u64, from: Option<&str>, entries: &[Value]) -> Value {
    let stretch = match from {
        Some(from) => json!({"from": from}),
        None => json!({}),
    };
    json!({
        "log": "here", "asOf": as_of, "view": "full", "stretches": [stretch],
        "entries": entries,
    })
}

/// The notice after the one that stood at `after`.
fn notice(after: u64, entries: &[Value]) -> Value {
    json!({"log": "here", "asOf": after + 1, "after": after, "view": "full", "entries": entries})
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

fn refusal(code: &str) -> PairedError {
    PairedError::Refused {
        code: code.into(),
        message: format!("the module's words for {code}"),
        detail: None,
    }
}

/// A computer whose Chat Views opens every watch and says nothing on it but
/// what a test sends.
fn chat_views() -> Arc<Recorder> {
    let recorder = Recorder::new();
    recorder.events(WATCH, Vec::new());
    recorder
}

/// What `recorder` was asked with `method`.
fn asked(recorder: &Recorder, method: &str) -> Vec<Asked> {
    let mut asked = recorder.asked();
    asked.retain(|asked| asked.method == method);
    asked
}

fn sessions_asked(recorder: &Recorder, method: &str) -> Vec<String> {
    asked(recorder, method)
        .iter()
        .map(|asked| asked.params["session"].as_str().unwrap().to_owned())
        .collect()
}

/// The app's side without a window: its store, its connection, and what the
/// windows would show.
struct World {
    live: Live,
    data: Data,
    files: Shown<Files>,
    here: Arc<Recorder>,
    screens: Vec<(Screen, Key, Sees)>,
    quick: QuickRoutes,
    ahead: bool,
    link: LinkControl,
}

impl World {
    fn new() -> Self {
        let (live, link) = LinkControl::start();
        let here = chat_views();
        live.stand_in_here(here.conn("this-computer"));
        Self {
            live,
            data: Data::new(Link::Connecting),
            files: Shown::default(),
            here,
            screens: Vec::new(),
            quick: QuickRoutes::new(),
            ahead: false,
            link,
        }
    }

    /// What the app's poll does with the feed.
    fn poll(&mut self) {
        self.live.take(&mut self.data, &mut self.files);
        self.live.rebind(&mut self.data);
        let ahead = self.ahead.then_some(AheadScreens {
            screen: Screen(1_000),
            panes: &[],
        });
        self.live
            .show_chat_lists(&mut self.data, &self.screens, &self.quick, ahead);
    }

    fn show(&mut self, screens: &[(Screen, Key, Sees)]) {
        self.screens = screens.to_vec();
        self.poll();
    }

    #[track_caller]
    fn until(&mut self, what: &str, ready: impl Fn(&Self) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !ready(self) {
            assert!(Instant::now() < deadline, "never saw {what}");
            std::thread::sleep(Duration::from_millis(2));
            self.poll();
        }
    }

    /// Polls for a while, for a test that nothing more happens.
    fn settle(&mut self) {
        for _ in 0..30 {
            std::thread::sleep(Duration::from_millis(2));
            self.poll();
        }
    }

    /// Lets time pass for the follower.
    fn pass(&mut self, seconds: u64) {
        ShownBy::quiet(&mut self.data.chat_lists)
            .clock
            .pass(Duration::from_secs(seconds));
        self.poll();
    }

    /// What the chat says, from its beginning to its end.
    fn said(&self, session: &str) -> Vec<String> {
        let Some(follow) = self.data.chat_list(&key(session)) else {
            return Vec::new();
        };
        let runs = follow.held().runs(View::Full);
        runs.iter()
            .flat_map(|run| &run.entries)
            .filter_map(|entry| entry.text().map(str::to_owned))
            .collect()
    }

    /// Shows one chat, waits for its watch, and gives the way to speak on it.
    fn watch(&mut self, session: &str, from: Option<&str>) -> UnboundedSender<Vec<u8>> {
        let events = self.here.next_live_events(WATCH);
        self.show(&[shown(PANE, session)]);
        events
            .send(bytes(&answer(1, from, &[entry(1, "5", "hello")])))
            .unwrap();
        self.until("the opening", |world| world.said(session) == ["hello"]);
        events
    }

    fn watches(&self) -> usize {
        asked(&self.here, WATCH).len()
    }

    /// Puts the Fonso `agent`, whose chat is `ses_<agent>`, into the fleet.
    fn fonso(&mut self, agent: &str) {
        let row = json!({
            "agentId": agent, "activity": "idle",
            "residence": {"harness": "broca", "session": format!("ses_{agent}"), "state": "active"},
        });
        self.data
            .residences
            .rows
            .insert(agent.into(), serde_json::from_value(row).unwrap());
    }

    /// Moves the Fonso `agent` to the paired computer behind `link`; without
    /// one, that computer hasn't answered yet.
    fn moves(&mut self, agent: &str, link: Option<&Arc<Recorder>>) {
        self.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX)],
            [(WORKSHOP.to_owned(), link.map(Recorder::link))],
        );
        self.data
            .places
            .by_agent
            .insert(agent.into(), elsewhere(agent, WORKSHOP_BOX, "Workshop"));
    }
}

#[test]
fn a_chat_is_watched_and_its_notices_land_in_order() {
    let mut world = World::new();
    let events = world.watch("a", None);
    let opened = asked(&world.here, WATCH);
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0].params["session"], "a");
    assert_eq!(opened[0].params["harness"], "broca");
    assert_eq!(opened[0].params["view"], "full");

    // Each follows on the one before, so one out of order would be missing
    // and have the watch opened again.
    for at in 1..=100 {
        let words = format!("word {at}");
        let after = notice(at, &[entry(at + 1, &format!("{:04}", 6000 + at), &words)]);
        events.send(bytes(&after)).unwrap();
    }
    world.until("the last word", |world| world.said("a").len() == 101);
    assert_eq!(world.said("a").last().unwrap(), "word 100");
    assert_eq!(world.watches(), 1);
}

#[test]
fn a_watch_that_ends_is_opened_again_from_what_is_held() {
    let mut world = World::new();
    let events = world.watch("a", None);
    drop(events);
    world.until("the end", |world| world.here.watching() == 0);
    world.settle();
    let again = world.here.next_live_events(WATCH);
    world.pass(5);
    world.until("the second watch", |world| world.watches() == 2);
    let params = &asked(&world.here, WATCH)[1].params;
    assert_eq!(
        (&params["log"], &params["after"]),
        (&json!("here"), &json!(1))
    );
    let on = json!({
        "log": "here", "asOf": 2, "after": 1, "view": "full", "entries": [entry(2, "6", "more")],
    });
    again.send(bytes(&on)).unwrap();
    world.until("what came meanwhile", |world| {
        world.said("a") == ["hello", "more"]
    });
}

#[test]
fn chat_beside_takes_the_undo_log_without_waiting_for_more_of_the_restore_log() {
    let lists: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/chat-restore-waiters-v1.2/thal-waiters-v1.2-468628ae.json"
    )))
    .unwrap();
    for form in ["held", "queued"] {
        for (view, name) in [(View::Full, "full"), (View::Simple, "simple")] {
            let restore = &lists[form]["restore"][name];
            let undo = &lists[form]["undo"][name];
            let restore_log = restore["log"].as_str().unwrap();
            let undo_log = undo["log"].as_str().unwrap();
            let at = restore["asOf"].as_u64().unwrap();
            let undo_at = undo["asOf"].as_u64().unwrap();
            assert!(restore_log.ends_with(":r2:59") && undo_log.ends_with(":r2:122"));

            let mut world = World::new();
            let chat = key(form);
            let events = world.here.next_live_events(WATCH);
            world.show(&[(PANE, chat.clone(), sees(view))]);
            events.send(bytes(restore)).unwrap();
            world.until("the restore opening", |world| {
                world
                    .data
                    .held_chat_list(&chat)
                    .is_some_and(|follow| follow.held().resume(view) == Some((restore_log, at)))
            });
            assert_eq!(asked(&world.here, WATCH)[0].params["view"], name);

            // Both recordings contain some of the same entries. An entry
            // added only to the old log distinguishes replacement from merge.
            events
                .send(bytes(&json!({
                    "log": restore_log, "after": at, "asOf": at + 1, "view": name,
                    "entries": [entry(at + 1, "0000000999.00000", "Only in the old log")],
                })))
                .unwrap();
            world.until("the old log's additional entry", |world| {
                world.data.holds_entry(&chat, "m0000000999.00000")
            });

            // The chat service restarts when the backup exchange changes its store.
            drop(events);
            world.until("the restore watch ended", |world| {
                world.here.watching() == 0
            });
            world.settle();
            let again = world.here.next_live_events(WATCH);
            world.pass(5);
            world.until("the watch reopened", |world| world.watches() == 2);
            let resumed = &asked(&world.here, WATCH)[1].params;
            assert_eq!(resumed["log"], restore_log);
            assert_eq!(resumed["after"], at + 1);
            again.send(bytes(undo)).unwrap();
            world.until("the undo opening on the new watch", |world| {
                world
                    .data
                    .held_chat_list(&chat)
                    .is_some_and(|follow| follow.held().resume(view) == Some((undo_log, undo_at)))
            });
            assert!(
                world
                    .data
                    .holds_entry(&chat, &format!("app-{form}-waiting-at-backup"))
            );
            assert!(!world.data.holds_entry(&chat, "m0000000999.00000"));
            assert_eq!(world.watches(), 2);
            assert!(asked(&world.here, READ).is_empty());
        }
    }
}

#[test]
fn a_refusal_is_how_a_watch_ends_and_is_said_and_logged() {
    let mut world = World::new();
    world
        .here
        .end_watch(WATCH, Err(refusal("chat_not_readable")));
    let lines = log::capture(|| {
        world.show(&[shown(PANE, "a")]);
        world.until("the refusal", |world| {
            world.data.chat_list_words(&key("a")).is_some()
        });
    });
    assert_eq!(
        world.data.chat_list_words(&key("a")).as_deref(),
        Some("This chat can’t be shown in the app.")
    );
    let said = lines.iter().find(|line| line.contains("chat list: a: "));
    let said = said.expect("a line for the refusal");
    assert!(
        said.contains("chat_not_readable")
            && said.contains("the module's words for chat_not_readable"),
        "{said}"
    );
    // It is final: nothing asks again.
    world.pass(300);
    world.settle();
    assert_eq!(world.watches(), 1);
}

#[test]
fn an_older_chat_views_is_named_with_what_to_do() {
    let mut world = World::new();
    *world.data.this_computer = Some("Studio".into());
    world.show(&[shown(PANE, "a")]);
    for _ in 0..4 {
        world.here.end_watch(WATCH, Err(refusal("unknown_method")));
        world.pass(70);
        world.settle();
    }
    assert_eq!(
        world.data.chat_list_words(&key("a")).as_deref(),
        Some("Update CortexKit on Studio to read this chat.")
    );
}

/// A change from Simple to the whole chat opens another watch. What the old
/// one had sent, but the window hadn't taken yet, belongs to no watch.
#[test]
fn what_a_dropped_watch_still_had_on_its_way_changes_nothing() {
    let mut world = World::new();
    let simple = world.here.next_live_events(WATCH);
    let _whole = world.here.next_live_events(WATCH);
    world.show(&[(PANE, key("a"), sees(View::Simple))]);
    simple
        .send(bytes(&answer(1, None, &[entry(1, "5", "hello")])))
        .unwrap();
    world.until("the opening taken", |world| world.here.handled(WATCH) == 1);
    world.settle();
    let taken = world.here.handled(WATCH);
    simple
        .send(bytes(&notice(1, &[entry(2, "6", "from the old watch")])))
        .unwrap();
    let deadline = Instant::now() + Duration::from_secs(5);
    while world.here.handled(WATCH) == taken {
        assert!(Instant::now() < deadline, "the notice was never handed on");
        std::thread::sleep(Duration::from_millis(1));
    }
    // It waits for the window now. The window changes its view first.
    world.screens = vec![shown(PANE, "a")];
    world
        .live
        .show_chat_lists(&mut world.data, &world.screens, &world.quick, None);
    world.until("the second watch", |world| world.watches() == 2);
    world.settle();
    let follow = world.data.chat_list(&key("a")).unwrap();
    assert!(follow.held().entry("m6").is_none());
    assert_eq!(world.here.watching(), 1, "the old watch is closed");
}

#[test]
fn leaving_and_coming_back_ten_times_opens_no_second_watch() {
    let mut world = World::new();
    let _events = world.watch("a", None);
    let _other = world.here.next_live_events(WATCH);
    for _ in 0..10 {
        world.show(&[shown(PANE, "b")]);
        world.poll();
        assert_eq!(world.said("a"), ["hello"], "what is held stays held");
        world.show(&[shown(PANE, "a")]);
        world.poll();
        assert_eq!(world.said("a"), ["hello"]);
    }
    world.settle();
    assert_eq!(sessions_asked(&world.here, WATCH), ["a", "b"]);
    assert_eq!(asked(&world.here, READ).len(), 0);

    // With nothing new to say, a poll writes nothing a pane could read.
    let version = ShownBy::version(&world.data.chat_lists);
    world.settle();
    assert_eq!(ShownBy::version(&world.data.chat_lists), version);
}

#[test]
fn four_reads_are_out_at_once_and_the_chat_touched_last_goes_first() {
    let sessions = ["a", "b", "c", "d", "e", "f", "g"];
    let mut world = World::new();
    world.here.reply(
        READ,
        bytes(&json!({
            "log": "here", "asOf": 1, "view": "full", "stretches": [{"before": "5"}],
            "entries": [entry(1, "4", "older")],
        })),
    );
    // Each chat has a screen, its newest entry held and more above. No read
    // is answered yet.
    let (mut screens, mut watches, mut out) = (Vec::new(), Vec::new(), Vec::new());
    for (at, session) in sessions.iter().enumerate() {
        let events = world.here.next_live_events(WATCH);
        out.push(world.here.pause_reply(READ));
        screens.push(shown(Screen(at as u64), session));
        world.show(&screens);
        world.until("the watch", |world| world.watches() == at + 1);
        events
            .send(bytes(&answer(1, Some("5"), &[entry(1, "5", session)])))
            .unwrap();
        world.until("the opening", |world| world.said(session) == [*session]);
        world.until("its read, or its turn", |world| {
            asked(&world.here, READ).len() == (at + 1).min(READS)
        });
        watches.push(events);
    }
    world.settle();
    assert_eq!(sessions_asked(&world.here, READ), ["a", "b", "c", "d"]);
    assert_eq!(world.here.watching(), 7, "watches don't wait for a turn");

    // Somebody scrolls in the fifth chat, so it comes before the others.
    screens[4].2.at_end = false;
    screens[4].2.between = Some(("m5".into(), "m5".into()));
    world.show(&screens);
    // The last pause waits for the fifth read; each of the others is let go
    // in turn, so that one place comes free at a time.
    let mut waiting = out.split_off(READS - 1);
    let mut out: std::collections::VecDeque<_> = out.into();
    out.push_back(waiting.remove(0));
    out.push_back(waiting.pop().unwrap());
    for read in 5..=7 {
        out.pop_front().unwrap().send(()).unwrap();
        world.until("the next read", |world| {
            asked(&world.here, READ).len() == read
        });
        world.settle();
        assert_eq!(asked(&world.here, READ).len(), read, "one place, one read");
        if read < 7 {
            out.push_back(world.here.pause_reply(READ));
        }
    }
    drop(out);
    world.until("every read", |world| {
        sessions
            .iter()
            .all(|session| world.said(session) == ["older", session])
    });
    assert_eq!(
        sessions_asked(&world.here, READ),
        ["a", "b", "c", "d", "e", "g", "f"]
    );
}

/// The reply is made up: nobody has recorded one of this operation yet.
#[test]
fn messages_are_taken_back_where_the_chat_is_read() {
    let mut world = World::new();
    let ids = vec!["c-1".to_owned(), "c-2".to_owned()];
    let sent =
        world
            .live
            .take_back_in_chat_list(&mut world.data, &key("a"), ids.clone(), |_, _| {
                panic!("nothing was sent")
            });
    assert!(!sent, "nothing shows the chat, so there is no way to it");

    world.fonso("planner");
    let _events = world.watch("ses_planner", None);
    const TAKE_BACK: &str = "session.chat_take_back";
    let made_up = json!({"result": {"gone": ["c-1"]}});
    world.here.reply(TAKE_BACK, bytes(&made_up));
    let (told, taken) = std::sync::mpsc::channel();
    let chat = key("ses_planner");
    assert!(
        world
            .live
            .take_back_in_chat_list(&mut world.data, &chat, ids, move |_, gone| {
                told.send(gone).unwrap()
            })
    );
    world.until("the request", |world| {
        !asked(&world.here, TAKE_BACK).is_empty()
    });
    let mut gone = None;
    let deadline = Instant::now() + Duration::from_secs(10);
    while gone.is_none() {
        assert!(Instant::now() < deadline, "no answer");
        world.poll();
        gone = taken.try_recv().ok();
    }
    assert_eq!(gone, Some(Ok(vec!["c-1".to_owned()])));
    let sent = asked(&world.here, TAKE_BACK);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].write, "it goes as a change, not as a read");
    assert_eq!(
        sent[0].params,
        json!({"harness": "broca", "session": "ses_planner", "ids": ["c-1", "c-2"]})
    );
}

#[test]
fn a_chat_moves_to_another_computer_with_its_fonso() {
    let mut world = World::new();
    for agent in ["planner", "scout"] {
        world.fonso(agent);
    }
    let _planners = world.watch("ses_planner", None);
    let planner = shown(PANE, "ses_planner");
    let scout = shown(Screen(2), "ses_scout");
    world.show(&[planner.clone(), scout.clone()]);
    world.until("both watches", |world| world.watches() == 2);

    // The other computer is known, but its link isn't there yet.
    world.moves("planner", None);
    world.settle();
    assert_eq!(world.here.watching(), 1, "only the scout's stays open");
    assert_eq!(world.said("ses_planner"), ["hello"], "what is held stays");

    let workshop = chat_views();
    let there = workshop.next_live_events(WATCH);
    world.moves("planner", Some(&workshop));
    world.until("the watch there", |_| workshop.watching() == 1);
    let mut moved = answer(9, None, &[entry(9, "1", "hello from the workshop")]);
    moved["log"] = "workshop".into();
    there.send(bytes(&moved)).unwrap();
    world.until("the other computer's list", |world| {
        world.said("ses_planner") == ["hello from the workshop"]
    });
    assert_eq!(
        sessions_asked(&world.here, WATCH),
        ["ses_planner", "ses_scout"],
        "the scout's watch had no part in it"
    );
}

#[test]
fn the_connection_goes_and_comes_back() {
    let mut world = World::new();
    connection_changed(&mut world.data, ConnectionState::Restored { epoch: 1 });
    let events = world.watch("a", None);
    connection_changed(&mut world.data, ConnectionState::Dropped);
    world.pass(300);
    world.settle();
    assert_eq!((world.watches(), world.here.watching()), (1, 0));
    assert_eq!(world.said("a"), ["hello"]);
    assert_eq!(world.data.chat_list_words(&key("a")), None, "no failure");
    drop(events);

    let again = world.here.next_live_events(WATCH);
    connection_changed(&mut world.data, ConnectionState::Restored { epoch: 2 });
    world.until("the watch again", |world| world.watches() == 2);
    again
        .send(bytes(&json!({
            "log": "here", "asOf": 2, "after": 1, "view": "full",
            "entries": [entry(2, "6", "more")],
        })))
        .unwrap();
    world.until("what came meanwhile", |world| {
        world.said("a") == ["hello", "more"]
    });

    // It went and came back between two polls.
    connection_changed(&mut world.data, ConnectionState::Dropped);
    connection_changed(&mut world.data, ConnectionState::Restored { epoch: 3 });
    world.until("the third watch", |world| world.watches() == 3);
}

#[test]
fn an_unlisted_fonsos_chat_stops_following_offscreen_but_can_be_read_again() {
    let mut world = World::new();
    world.fonso("planner");
    world.data.residences.read = true;
    world.data.fleet.replace(Vec::new());
    assert!(world.live.reach(&mut world.data, "planner").is_some());
    let pane = shown(PANE, "ses_planner");
    let _events = world.watch("ses_planner", None);

    world.show(&[]);
    assert_eq!(world.here.watching(), 1, "one list still names the Fonso");
    world.data.residences.rows.remove("planner");
    world.poll();
    world.until("the offscreen watch closed", |world| {
        world.here.watching() == 0
    });
    world.pass(60);
    assert_eq!(world.watches(), 1);

    world.show(std::slice::from_ref(&pane));
    world.until("the explicitly shown chat followed again", |world| {
        world.watches() == 2
    });
    world.show(&[]);
    world.until("the watch closed again", |world| world.here.watching() == 0);

    world.fonso("planner");
    world.show(&[pane]);
    world.until("the returning Fonso's chat followed again", |world| {
        world.watches() == 3
    });
}

/// A dialog on a transcript that has no rows yet says that it can't be reached for
/// as long as its computer is away, and until that computer has answered again.
#[test]
fn an_empty_transcript_says_that_its_computer_went_away_until_it_answers() {
    let mut world = World::new();
    let there = chat_views();
    let says = |world: &World| {
        world
            .data
            .transcript_notice(Some(&key("ses_w")), "Reading…")
    };
    world.fonso("w");
    world.moves("w", Some(&there));
    let unanswered = there.next_live_events(WATCH);
    world.show(&[shown(PANE, "ses_w")]);
    world.until("its watch", |_| asked(&there, WATCH).len() == 1);
    assert_eq!(says(&world), "Reading…");

    world.moves("w", None);
    world.settle();
    drop(unanswered);
    assert_eq!(says(&world), "Chat Views can’t be reached right now.");

    let events = there.next_live_events(WATCH);
    world.moves("w", Some(&there));
    world.until("its watch again", |_| asked(&there, WATCH).len() == 2);
    assert_eq!(says(&world), "Chat Views can’t be reached right now.");
    events
        .send(bytes(&answer(1, None, &[entry(1, "5", "hello")])))
        .unwrap();
    world.until("its rows", |world| world.said("ses_w") == ["hello"]);
    assert!(!world.data.chat_way_lost(&key("ses_w")));
}

/// Chat Views refuses the watch that is one too many, and a chat stands still without
/// one.
#[test]
fn chats_never_want_more_watches_than_there_are() {
    let mut world = World::new();
    for at in 0..20 {
        world.show(&[shown(PANE, &format!("chat {at}"))]);
        let watched = ShownBy::peek(&world.data.chat_lists).chats.watched();
        assert!(watched <= watches::OF_LISTS, "{watched} after {at}");
    }
    let watched = ShownBy::peek(&world.data.chat_lists).chats.watched();
    assert_eq!(watched, watches::OF_LISTS);
    const { assert!(watches::OF_LISTS < watches::MOST) };
}

#[test]
fn the_chat_on_screen_is_asked_for_first_when_the_connection_is_back() {
    let mut world = World::new();
    connection_changed(&mut world.data, ConnectionState::Restored { epoch: 1 });
    for at in 0..12 {
        world.show(&[shown(PANE, &format!("chat {at}"))]);
    }
    world.show(&[shown(PANE, "chat 5")]);
    connection_changed(&mut world.data, ConnectionState::Restored { epoch: 2 });
    world.poll();
    let tasks = &ShownBy::peek(&world.data.chat_lists).tasks;
    let mut asked: Vec<_> = tasks
        .iter()
        .filter(|(_, task)| task.read_over.is_none())
        .map(|((chat, _), task)| (task.number, chat.1.as_str()))
        .collect();
    asked.sort_unstable();
    let asked: Vec<&str> = asked.into_iter().map(|(_, chat)| chat).collect();
    let next = (0..12).rev().filter(|at| *at != 5);
    let next: Vec<String> = next.map(|at| format!("chat {at}")).collect();
    assert_eq!(asked[0], "chat 5");
    assert_eq!(asked[1..], next, "then the ones shown last");
}

#[test]
fn a_chat_that_gets_nothing_new_for_ten_seconds_says_so_until_it_does() {
    let mut world = World::new();
    world.fonso("planner");
    let events = world.watch("ses_planner", None);
    let chat = key("ses_planner");
    // A watch that is quiet for longer than 45 seconds is opened again.
    world.pass(40);
    assert!(!world.data.chat_stands_still(&chat), "a quiet chat is none");
    assert_eq!(world.watches(), 1);

    // Chat Views has no room for its watch.
    for _ in 0..8 {
        world.here.end_watch(WATCH, Err(refusal("watch_capacity")));
    }
    drop(events);
    world.until("the end", |world| world.here.watching() == 0);
    world.settle();
    world.pass(9);
    assert!(!world.data.chat_stands_still(&chat), "it may be back soon");
    world.pass(2);
    assert!(world.data.chat_stands_still(&chat));
    // Nobody reads it of a chat that has no way to its computer: that is said
    // elsewhere.
    world.moves("planner", None);
    world.settle();
    assert!(!world.data.chat_stands_still(&chat));

    let workshop = chat_views();
    let there = workshop.next_live_events(WATCH);
    world.moves("planner", Some(&workshop));
    world.until("the watch there", |_| workshop.watching() == 1);
    world.pass(11);
    assert!(
        world.data.chat_stands_still(&chat),
        "one that has said nothing yet doesn't count"
    );
    let first = [entry(1, "5", "hello"), state(2, false)];
    there.send(bytes(&answer(2, None, &first))).unwrap();
    world.until("its first answer", |world| {
        !world.data.chat_stands_still(&chat)
    });
}

/// The recorded chat whose program goes away and comes back while it is open.
#[test]
fn an_open_chat_says_which_program_is_not_running_until_it_is_back() {
    let told: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/chat-list-runner-away-v1/runner-away.json"
    )))
    .unwrap();
    let mut world = World::new();
    world.fonso("planner");
    let events = world.here.next_live_events(WATCH);
    let chat = key("ses_planner");
    world.show(&[shown(PANE, "ses_planner")]);
    events.send(bytes(&told["opened"][0])).unwrap();
    world.until("the chat", |world| world.data.chat_is_read(&chat));
    world.pass(11);
    assert_eq!(world.data.chat_still_words(&chat), None);

    for notice in told["runnerOff"].as_array().unwrap() {
        events.send(bytes(notice)).unwrap();
    }
    world.settle();
    world.pass(9);
    assert_eq!(
        world.data.chat_still_words(&chat),
        None,
        "it may be back soon"
    );
    world.pass(2);
    assert_eq!(
        world.data.chat_still_words(&chat).as_deref(),
        Some(
            "Model Runner isn\u{2019}t running right now. The chat goes on when it\u{2019}s back."
        )
    );
    // The watch ends, and the next one is answered with the newest entries.
    drop(events);
    world.until("the end", |world| world.here.watching() == 0);
    world.settle();
    let back = world.here.next_live_events(WATCH);
    world.pass(5);
    world.until("the second watch", |world| world.watches() == 2);
    back.send(bytes(&told["runnerBack"][0])).unwrap();
    world.until("the chat goes on", |world| {
        world.data.chat_still_words(&chat).is_none()
    });
}

/// While a chat's program is away, each new watch gets one answer and then the
/// refusal. The line over the rows stays where it is through all of them.
#[test]
fn the_line_about_a_program_that_is_away_stays_through_every_attempt() {
    let told: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/fixtures/chat-list-runner-away-v1/runner-away.json"
    )))
    .unwrap();
    let away = || PairedError::Refused {
        code: told["thenRefused"][0]["code"].as_str().unwrap().into(),
        message: "no".into(),
        detail: Some(told["thenRefused"][0]["detail"].clone()),
    };
    let line =
        "Model Runner isn\u{2019}t running right now. The chat goes on when it\u{2019}s back.";
    let mut world = World::new();
    world.fonso("planner");
    let chat = key("ses_planner");
    world.here.end_watch(WATCH, Err(away()));
    let mut events = world.here.next_live_events(WATCH);
    world.show(&[shown(PANE, "ses_planner")]);
    // The chat's own entry says nothing of it: it was read while all was well.
    events.send(bytes(&told["opened"][0])).unwrap();
    world.until("the chat", |world| world.data.chat_is_read(&chat));

    let mut answer = told["openedAgain"][0].clone();
    answer["after"] = told["opened"][0]["asOf"].clone();
    for attempt in 1..7 {
        world.here.end_watch(WATCH, Err(away()));
        let next = world.here.next_live_events(WATCH);
        drop(std::mem::replace(&mut events, next));
        world.until("the end", |world| world.here.watching() == 0);
        world.settle();
        let says = world.data.chat_still_words(&chat);
        // Longer than any pause between two attempts.
        world.pass(61);
        world.until("the next watch", |world| world.watches() == attempt + 1);
        events.send(bytes(&answer)).unwrap();
        world.settle();
        if attempt > 2 {
            assert_eq!(says.as_deref(), Some(line), "before attempt {attempt}");
            let says = world.data.chat_still_words(&chat);
            assert_eq!(says.as_deref(), Some(line), "in attempt {attempt}");
        }
        // The next one goes on from here, with nothing new.
        answer["after"] = answer["asOf"].clone();
    }
}

/// Chat Views knows a new Fonso's chat only once its program has made it. Till
/// then the chat isn't called gone, and it is there as soon as it is made.
#[test]
fn a_new_fonsos_chat_is_called_gone_only_after_a_minute() {
    let mut world = World::new();
    // The test advances this clock itself. Time spent waiting for the
    // recorder to answer must not add another minute on a busy machine.
    ShownBy::quiet(&mut world.data.chat_lists).clock.pause();
    world.fonso("planner");
    let chat = key("ses_planner");
    let isnt_known = |world: &World| {
        let refused = refusal("unknown_session");
        world.here.end_watch(WATCH, Err(refused));
    };
    isnt_known(&world);
    world.show(&[shown(PANE, "ses_planner")]);
    // The follower reports a temporary refusal only if the first retry
    // fails too. Advance its clock after the app has taken the first end.
    world.until("the first refusal was taken", |world| {
        world.watches() == 1 && ShownBy::peek(&world.data.chat_lists).tasks.is_empty()
    });
    assert_eq!(world.data.chat_list_words(&chat), None);
    isnt_known(&world);
    world.pass(1);
    world.until("Chat Views refuses the new session again", |world| {
        world.data.chat_list_words(&chat).is_some()
    });
    assert_eq!(world.watches(), 2);
    assert_eq!(world.data.fonso_chat_words(&chat), None);
    isnt_known(&world);
    world.pass(58);
    assert_eq!(world.data.fonso_chat_words(&chat), None);
    let words = world.data.chat_list_words(&chat);
    assert_eq!(words.as_deref(), Some("This chat is no longer kept."));
    world.pass(1);
    assert_eq!(world.data.fonso_chat_words(&chat), words);

    let lists = ShownBy::quiet(&mut world.data.chat_lists);
    assert!(lists.by[&chat].still, "the window was woken for it");
}

/// The window is woken to say that a chat stands still: at rest nothing else would
/// draw a frame.
#[test]
fn the_window_wakes_when_a_chat_has_stood_still_for_long_enough() {
    let mut world = World::new();
    world.show(&[shown(PANE, "a")]);
    world.until("the watch", |world| world.watches() == 1);
    let lists = ShownBy::quiet(&mut world.data.chat_lists);
    let (at, now) = (lists.alarm.as_ref().unwrap().0, lists.clock.now());
    assert!(at <= now + STILL_AFTER, "{at} is after {now}");
}

#[test]
fn what_was_read_beside_a_chat_goes_with_its_list() {
    use alfonso_core::step_log::ExactRead;

    let mut world = World::new();
    world.show(&[shown(PANE, "a")]);
    let read = |data: &mut Data, session: &str| {
        let whole = ExactRead::stopped();
        data.exact_steps.set(key(session), "m1".into(), whole);
        data.call_words.begin_for_test(&key(session));
    };
    let held = |data: &Data, session: &str| {
        let chat = key(session);
        (data.exact_steps.holds(&chat), data.call_words.holds(&chat))
    };
    read(&mut world.data, "a");
    let others = |world: &mut World, name: &str| {
        for at in 0..ROOM.held {
            world.show(&[shown(PANE, &format!("{name} {at}"))]);
        }
    };
    world.show(&[shown(PANE, "b")]);
    assert_eq!(held(&world.data, "a"), (true, true), "its list is held");
    others(&mut world, "other");
    assert!(world.data.held_chat_list(&key("a")).is_none());
    assert_eq!(held(&world.data, "a"), (false, false));
}

#[test]
fn a_place_to_go_to_is_read_around_and_said_under_its_number() {
    let mut world = World::new();
    // Asked for in the same moment as the chat, before it is held.
    let _events = {
        let events = world.here.next_live_events(WATCH);
        world.screens = vec![shown(PANE, "a")];
        let missing = world.live.find_in_chat_list(
            &mut world.data,
            &key("a"),
            Target::Message("nowhere".into()),
        );
        world.here.reply(
            READ,
            bytes(&json!({
                "log": "here", "asOf": 1, "view": "full", "neverSeen": ["nowhere"],
            })),
        );
        world.poll();
        events
            .send(bytes(&answer(1, None, &[entry(1, "5", "hello")])))
            .unwrap();
        world.until("the answer", |world| {
            world.data.chat_list_found(&key("a")) == Some((missing, &Found::Gone))
        });
        events
    };
    let here =
        world
            .live
            .find_in_chat_list(&mut world.data, &key("a"), Target::Message("m5".into()));
    world.until("the second answer", |world| {
        world.data.chat_list_found(&key("a")) == Some((here, &Found::Here("m5".into())))
    });
}

/// A row of a page: what the person asked, or a reply.
fn row(at: u64, role: &str, words: &str) -> Value {
    json!({
        "messageId": format!("m{at}"), "ordinal": at, "role": role,
        "parts": [{"type": "text", "text": words}],
    })
}

/// A sample goes on without a connection, also after its chat has lost its watch
/// to others, and can be replaced by another one.
#[test]
fn a_sample_is_held_and_goes_on_like_a_chat_that_is_read() {
    let mut world = World::new();
    let page = json!({"nextBeforeOrdinal": 2, "messages": [row(2, "user", "Go")]});
    let mut sample = Sample::of_page(&page);
    let (chat, data) = (key("a"), &mut world.data);
    data.hold_chat_list(&chat, &sample);
    let first = data.chat_list_revision(&chat);
    assert!(first > 0);

    let mut writes = row(3, "assistant", "On it");
    writes.as_object_mut().unwrap().remove("ordinal");
    data.hear_chat_list(&chat, &sample.writes(&writes));
    writes["parts"][0]["text"] = "On it, now".into();
    data.hear_chat_list(&chat, &sample.writes(&writes));
    assert_eq!(world.said("a"), ["Go", "On it, now"]);

    for other in 0..=ROOM.watched {
        let of = Sample::of_page(&json!({"messages": [row(1, "user", "Hi")]}));
        world
            .data
            .hold_chat_list(&key(&format!("other {other}")), &of);
    }
    let above = json!({"messages": [row(1, "user", "Hello")]});
    let data = &mut world.data;
    let version = ShownBy::version(&data.chat_lists);
    data.hear_chat_list(&chat, &sample.reads_above(&above));
    let stored = [row(3, "assistant", "On it, now.")];
    data.hear_chat_list(&chat, &sample.stores(&stored));
    assert!(data.chat_list_revision(&chat) > first);
    assert!(ShownBy::version(&data.chat_lists) > version);
    assert_eq!(world.said("a"), ["Hello", "Go", "On it, now."]);

    let page = json!({"nextBeforeOrdinal": 1, "messages": [row(1, "user", "Anew")]});
    let another = Sample::of_page(&page);
    world.data.hold_chat_list(&chat, &another);
    assert_eq!(world.said("a"), ["Anew"]);
    assert_eq!(world.data.chat_list_words(&chat), None);
    assert_eq!(world.watches() + asked(&world.here, READ).len(), 0);
}

/// A folder of the test's own, removed with it.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let name = format!("alfonso-chat-list-{name}-{}", std::process::id());
        let path = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&path);
        Self(path)
    }

    fn files(&self) -> usize {
        std::fs::read_dir(&self.0).map_or(0, Iterator::count)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl World {
    /// Waits until every copy given to the folder is written.
    fn copies_done(&mut self) {
        let lists = ShownBy::peek(&self.data.chat_lists);
        lists.shelf.as_ref().expect("a folder").wait();
    }
}

#[test]
fn a_copy_is_written_when_a_turn_ends_and_read_at_the_next_start() {
    let scratch = Scratch::new("next-start");
    let mut world = World::new();
    world.data.keep_chat_lists_in(Some(&scratch.0));
    world.fonso("a");
    world.data.decide_for_test("a");
    let events = world.watch("ses_a", None);
    world.copies_done();
    assert_eq!(scratch.files(), 0, "nothing ended yet");
    let say = |after, entries: &[Value]| events.send(bytes(&notice(after, entries))).unwrap();
    say(1, &[state(2, true), entry(2, "6", "thinking about it")]);
    say(2, &[entry(3, "7", "done"), state(3, false)]);
    world.until("the last words", |world| world.said("ses_a").len() == 3);
    world.copies_done();
    assert_eq!(scratch.files(), 1);

    let mut next = World::new();
    next.data.keep_chat_lists_in(Some(&scratch.0));
    next.fonso("a");
    next.data.decide_for_test("a");
    next.show(&[shown(PANE, "ses_a")]);
    next.until("the copy", |world| !world.said("ses_a").is_empty());
    assert_eq!(next.said("ses_a"), ["hello", "thinking about it", "done"]);
    next.until("the watch", |world| world.watches() == 1);
    let params = &asked(&next.here, WATCH)[0].params;
    assert_eq!(
        (&params["log"], &params["after"]),
        (&json!("here"), &json!(3))
    );
}

#[test]
fn a_copy_is_written_when_a_chat_is_left_and_goes_when_no_app_may_read_it() {
    let scratch = Scratch::new("left");
    let mut world = World::new();
    world.data.keep_chat_lists_in(Some(&scratch.0));
    world.fonso("a");
    world.data.decide_for_test("a");
    let events = world.watch("ses_a", None);
    world.show(&[]);
    world.copies_done();
    assert_eq!(scratch.files(), 1);
    // Left again without a change, it isn't written again.
    std::fs::remove_dir_all(&scratch.0).unwrap();
    world.show(&[shown(PANE, "ses_a")]);
    world.show(&[]);
    world.copies_done();
    assert_eq!(scratch.files(), 0);

    world.show(&[shown(PANE, "ses_a")]);
    events
        .send(bytes(&notice(1, &[entry(2, "6", "more")])))
        .unwrap();
    world.until("more", |world| world.said("ses_a").len() == 2);
    world.show(&[]);
    world.copies_done();
    assert_eq!(scratch.files(), 1);
    world.show(&[shown(PANE, "ses_a")]);
    drop(events);
    world
        .here
        .end_watch(WATCH, Err(refusal("chat_not_readable")));
    world.until("the end", |world| world.here.watching() == 0);
    world.settle();
    world.pass(5);
    world.until("the refusal", |world| {
        world.data.chat_list_words(&key("ses_a")).is_some()
    });
    world.show(&[]);
    world.copies_done();
    assert_eq!(scratch.files(), 0);
}

/// A worker's transcript is opened once and seldom again.
#[test]
fn a_workers_transcript_leaves_no_copy() {
    let scratch = Scratch::new("worker");
    let mut world = World::new();
    world.data.keep_chat_lists_in(Some(&scratch.0));
    world.fonso("a");
    world.data.decide_for_test("a");
    let _events = world.watch("a worker of a", None);
    let lists = ShownBy::quiet(&mut world.data.chat_lists);
    let record = lists.by.get_mut(&key("a worker of a")).unwrap();
    assert!(record.changed);
    record.fonso = Some("a".into());
    world.show(&[]);
    world.copies_done();
    assert_eq!(scratch.files(), 0);
}

/// Leaving the account takes the copies of paired computers' chats along
/// (`screen_tests/sessions_rail/delete.rs`), and those of this computer's stay.
#[test]
fn the_copy_of_a_chat_on_this_computer_stays_when_the_account_is_left() {
    let scratch = Scratch::new("account");
    let mut world = World::new();
    world.data.keep_chat_lists_in(Some(&scratch.0));
    world.fonso("near");
    world.data.decide_for_test("near");
    let _events = world.watch("ses_near", None);
    world.data.chats_without_account(true);
    world.show(&[]);
    world.copies_done();
    assert!(world.data.chat_copy(&key("ses_near")).exists());
}

#[test]
fn only_a_live_window_of_the_persons_own_keeps_copies() {
    let own = Run::classify(false, false, false, false, false);
    if dirs::cache_dir().is_some() {
        let folder = copies_folder(own, false).expect("a folder");
        assert!(folder.ends_with("Alfonso/chats"), "{}", folder.display());
    }
    let scripted = Run::classify(false, false, true, false, false);
    let headless = Run::classify(false, true, false, false, false);
    let review = Run::classify(false, false, false, false, true);
    let sample = Run::classify(true, false, false, false, false);
    let picture = own.with_pictures(true);
    for run in [scripted, headless, review, sample, picture] {
        assert_eq!(copies_folder(run, false), None, "{run:?}");
    }
    assert_eq!(copies_folder(own, true), None, "one window only looks");

    // Without a folder a chat is read and left like any other.
    let mut world = World::new();
    world.data.keep_chat_lists_in(None);
    let _events = world.watch("a", None);
    world.show(&[]);
    assert!(ShownBy::peek(&world.data.chat_lists).shelf.is_none());
}

/// A quick session's computer is known only from its row, so its chat is read
/// over the link handed in for it, and nowhere while there is none.
#[test]
fn a_quick_session_is_read_over_the_link_given_for_it() {
    use crate::source::quick_sessions::chats;
    use crate::source::quick_sessions::recorders::row;
    use crate::source::quick_sessions::tests::{A, Rig, row_key};

    let mut rig = Rig::new();
    let studio = rig.pair("fa", A);
    studio.script.set_rows(vec![row(A, "Studio", "qs_a")]);
    rig.show_sessions(1, true);
    rig.until("the row", |rig| rig.rows(1, A) == ["qs_a"]);
    let here = chat_views();
    rig.rt.update(|s, _| {
        s.live
            .as_ref()
            .unwrap()
            .stand_in_here(here.conn("this-computer"));
        chats::show(s, crate::state::FIRST, &row_key(A, "qs_a")).unwrap();
    });
    // The computer is in the chat's name here, and not in what is asked.
    let watched = |studio: &Arc<crate::source::quick_sessions::recorders::Recorder>| {
        let calls = studio.take_captured();
        let bodies = calls.iter().map(|call| String::from_utf8_lossy(&call.body));
        let watches: Vec<_> = bodies.filter(|body| body.contains(WATCH)).collect();
        assert!(
            watches
                .iter()
                .all(|body| body.contains(r#""quick-session-chat""#))
        );
        watches.len()
    };

    // Its computer has no link proven for quick sessions yet.
    rig.settle();
    assert_eq!(watched(&studio), 0);

    rig.ready_paired(A, &studio);
    rig.settle();
    assert!(watched(&studio) > 0);
    assert_eq!(asked(&here, WATCH).len(), 0, "never on this computer");
}
