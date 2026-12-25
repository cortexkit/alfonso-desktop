//! A quick session's Cache pane, over the model steps Spending Tracker
//! stored of the session. Those are named by harness and session id alone,
//! so the pane is there only for a session whose page has one and that no
//! other could be mistaken for: its room is kept until the computer's whole
//! list says so, closes up once if it doesn't, and stays from then on. The
//! steps are asked for once each time the pane comes into sight, on the
//! session's own computer, and go as soon as they might be another's.

use alfonso_core::panes::cache::UNAVAILABLE as CACHE_UNAVAILABLE;
use alfonso_core::panes::context_map::READING;
use alfonso_core::views::{Component, Extent, Node, column, row};

use super::super::isolation::listed_beside_fonsos;
use super::super::{FONSOS, focus, focused, rect_of};
use super::holds::first_message;
use super::panes::{elsewhere, take_chats_out};
use super::readers::{arrange, pane_of, tabbed};
use super::*;
use crate::holder::pane_key;
use crate::screen_tests::menus;
use crate::source::quick_sessions::area::visit::CachePanes;
use crate::source::quick_sessions::look::UNAVAILABLE;
use crate::source::quick_sessions::recorders::{asked as name_of, page};
use crate::source::quick_sessions::tests::{B, key};

const STEPS: &str = "usage.cache.steps";
const BREAKDOWN: &str = "session_data.read token_breakdown";

/// Spending Tracker's recorded answer of three steps, for the session
/// `params` ask about.
fn steps(params: &Value) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/usage-cache-steps-v1/reply-streaming.json");
    let mut reply: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    reply["result"]["harness"] = params["harness"].clone();
    reply["result"]["session"] = params["session"].clone();
    reply
}

/// Has the session's computer answer every reader, the Cache's with it.
pub(in super::super) fn serve(a: &Recorder) {
    super::readers::serve(a);
    a.script.serve(STEPS, steps);
}

/// A Cache strip over the Chat.
fn strip_over_chat() -> Node {
    column(vec![
        (Node::pane(46, Component::Cache), Extent::Px(48.)),
        (Node::pane(40, Component::Chat), Extent::Fr(1.)),
    ])
}

/// The Cache with half the window, beside the Chat.
fn beside_chat() -> Node {
    row(vec![
        (Node::pane(46, Component::Cache), Extent::Fr(1.)),
        (Node::pane(40, Component::Chat), Extent::Fr(1.)),
    ])
}

/// Studio listing `runner`'s session, whose page's group is `body`.
fn ready(runner: Runner, body: Node) -> (Rig, Arc<Recorder>) {
    let (mut rig, a) = listed_beside_fonsos(runner);
    arrange(&mut rig, body);
    serve(&a);
    a.take_captured();
    (rig, a)
}

/// Queues what the OpenCode chat is read with again: a chat read before asks
/// what came since, and reads its newest page where the answer doesn't say.
fn queue_again(a: &Recorder) {
    a.script
        .queue_altered(Archive::ChatV1, "opencode2-01-page", |_| {});
    queue_chat(a, Runner::OpenCode, Archive::ChatV2);
}

/// Presses the row of the session and waits for its chat.
fn press_row(rig: &mut Rig, a: &Recorder, runner: Runner) -> QuickChatKey {
    queue_chat(a, runner, Archive::ChatV2);
    press_queued(rig)
}

/// Presses the row of the session, whose chat was read before.
fn press_again(rig: &mut Rig, a: &Recorder) {
    queue_again(a);
    press_queued(rig);
}

fn press_queued(rig: &mut Rig) -> QuickChatKey {
    click_row(&mut rig.rt, A, "qs_a");
    let chat = shown(rig).expect("the row's chat shows");
    until_details(rig, &chat);
    chat
}

fn until_details(rig: &mut Rig, chat: &QuickChatKey) {
    rig.until("the chat's details", |rig| {
        rig.host().chats.details(chat).is_some()
    });
    rig.frames(3);
}

/// What Magic Context and Spending Tracker were asked over `recorder` since
/// last looked, with the params of each request.
fn asked(recorder: &Recorder) -> Vec<(String, Value)> {
    recorder
        .take_captured()
        .into_iter()
        .filter(|got| got.kind == Kind::Call)
        .filter(|got| matches!(got.module, "magic-context" | "astrocyte"))
        .map(|got| {
            let body: Value = serde_json::from_slice(&got.body).unwrap();
            let name = name_of(body["method"].as_str().unwrap(), &body["params"]);
            (name, body["params"].clone())
        })
        // The speed of writing is read for the whole window on a clock of its
        // own, not for this session.
        .filter(|(name, _)| name != "usage.speed.read")
        .collect()
}

/// How often the stored steps were asked for since last looked, once
/// nothing more is on its way.
fn reads(rig: &mut Rig, recorder: &Recorder) -> usize {
    rig.settle();
    let asked = asked(recorder);
    asked.iter().filter(|(name, _)| name == STEPS).count()
}

fn cache(rig: &Rig) -> u64 {
    pane_of(&rig.rt, Component::Cache)
}

/// Whether window 1's session has a Cache pane, in sight or not.
fn has_cache(rig: &Rig) -> bool {
    let visit = visit(&rig.rt);
    let root = visit.tree();
    visit.panes().any(|pane| {
        visit.shows(pane, Component::Cache) || root.tabs_of(pane).contains(&Component::Cache)
    })
}

/// The key of the `part` the Cache draws for its step at `place`, from 1.
fn step(rig: &Rig, part: &str, place: usize) -> String {
    let pane = cache(rig);
    let number = crate::panes::cache::number_at(&rig.rt.state, pane, place);
    format!("cache-{pane}-{part}-{number}")
}

fn drawn_steps(rig: &Rig) -> bool {
    element(&rig.rt, &step(rig, "plot-step", 3)).is_some()
}

/// A session named as `qs_a`'s is, by the older of the two OpenCode
/// harnesses: Spending Tracker gives both the same name.
fn same_steps_row(id: &str) -> Value {
    let mut row = row_of(Runner::OpenCode.receipt(), A, "Studio", id);
    row["harness"] = json!("opencode");
    row["title"] = json!("The other OpenCode");
    row
}

fn own_row() -> Value {
    row_of(Runner::OpenCode.receipt(), A, "Studio", "qs_a")
}

/// Lets go of the rail's list, so the session shown next takes one of its
/// own, in two pages: the first has `first`, and the second comes once the
/// test sends what this gives.
fn in_two_pages(
    rig: &mut Rig,
    a: &Recorder,
    first: &[Value],
    second: Value,
) -> tokio::sync::oneshot::Sender<()> {
    press_switch(rig, FONSOS);
    rig.until("the rail's list let go", |_| a.open_watches() == 0);
    a.script.queue_page(page(first, Some("the-rest")));
    a.script.queue_page(second);
    a.answer_next("session.list");
    a.hold_next("session.list")
}

/// Shows the session with no press on a row, as the rail shows none now.
fn show(rig: &mut Rig, a: &Recorder, id: &'static str) -> QuickChatKey {
    queue_chat(a, Runner::OpenCode, Archive::ChatV2);
    rig.rt.update(|s, _| {
        assert!(area::open_chat(s, FIRST, &row_key(A, id)));
    });
    let chat = shown(rig).unwrap();
    until_details(rig, &chat);
    chat
}

fn toggle_zoom(rig: &mut Rig, pane: u64) {
    rig.rt.update(move |s, _| {
        let at = area::visit(s, FIRST).unwrap().at();
        assert!(area::toggle_zoom(s, FIRST, at, pane));
    });
    rig.frames(3);
}

#[test]
fn the_cache_reads_its_sessions_stored_steps_once_each_time_it_comes_into_sight() {
    let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
    let lists = a.script.lists();
    let chat = press_row(&mut rig, &a, Runner::OpenCode);
    rig.until("the steps drawn", drawn_steps);
    let pane = cache(&rig);
    assert!(element(&rig.rt, &format!("cache-{pane}-strip")).is_some());
    rig.settle();
    // The two OpenCode harnesses have one name there. Magic Context is asked
    // for nothing, neither a window for the chart nor why a prefix was lost.
    let params = json!({"harness": "opencode", "session": chat.session(), "limit": 1000});
    assert_eq!(asked(&a), [(STEPS.to_owned(), params)]);
    assert_eq!(a.script.lists(), lists, "the list was read again for it");
    // An Alfonso's Cache pane notes what it drew for reads of its own.
    let s = &rig.rt.state;
    let demands = s.windows.first().panes.cache.demands.borrow();
    assert!(!demands.contains_key(&pane), "{:?}", demands.keys());
    drop(demands);
    assert!(s.data.cache_notice(chat.session()).is_none());

    // Another window that shows it, at once or later, asks for nothing more.
    let visited = visit(&rig.rt).at();
    rig.rt.update(|s, _| {
        s.open_test_window("w2");
        let w2 = s.windows.id(Some("w2")).unwrap();
        assert!(area::open_chat(s, w2, &row_key(A, "qs_a")));
    });
    assert_eq!(reads(&mut rig, &a), 0, "the second window asked again");
    let second = area::visit(&rig.rt.state, Some("w2")).unwrap();
    assert_eq!(second.cache(), CachePanes::Kept);
    assert_ne!(second.at(), visited);
    rig.rt.update(|s, _| {
        let w2 = s.windows.id(Some("w2")).unwrap();
        area::leave(s, w2);
    });

    // Out of sight it reads nothing, and shown again it reads once more,
    // showing what it had meanwhile.
    let chat_pane = super::pane(&rig.rt);
    toggle_zoom(&mut rig, chat_pane);
    assert_eq!(reads(&mut rig, &a), 0);
    toggle_zoom(&mut rig, chat_pane);
    assert!(drawn_steps(&rig), "the last copy went");
    assert_eq!(reads(&mut rig, &a), 1);
    assert_eq!(a.script.lists(), lists);
}

/// Every pane a session can have, in two windows, once all of it is read:
/// nothing more is asked for, not when the minute turns either, and the
/// window asks for no other frame.
#[test]
fn every_pane_in_two_windows_at_rest_asks_for_nothing_and_draws_nothing() {
    let body = column(vec![
        (Node::pane(46, Component::Cache), Extent::Px(48.)),
        (super::readers::every_reader(), Extent::Fr(1.)),
    ]);
    let (mut rig, a) = ready(Runner::OpenCode, body);
    press_row(&mut rig, &a, Runner::OpenCode);
    rig.rt.update(|s, _| {
        s.open_test_window("w2");
        let w2 = s.windows.id(Some("w2")).unwrap();
        assert!(area::open_chat(s, w2, &row_key(A, "qs_a")));
    });
    let map = pane_of(&rig.rt, Component::ContextMap);
    click_key(&mut rig.rt, &format!("tab-{map}-context map"));
    rig.until("the steps drawn", drawn_steps);
    until_drawn(&mut rig, "Reasoning");
    rig.rt.pointer_leave();
    rig.rt.update(|_, tx| tx.blur());
    rig.settle();
    // The window's own watches, for approvals and open questions, which this
    // computer's recordings don't answer, are tried again after a while. They
    // name no session and go to neither of the modules its panes read.
    let of_a_session = || -> Vec<Value> {
        a.take_captured()
            .into_iter()
            .map(|got| (got.module, serde_json::from_slice(&got.body).unwrap()))
            .filter(|(module, body): &(_, Value)| {
                matches!(*module, "magic-context" | "astrocyte")
                    || !body["params"]["session"].is_null()
            })
            .map(|(_, body)| body)
            .collect()
    };
    assert!(!of_a_session().is_empty(), "no pane was read");
    let sent = a.script.sent();
    for _ in 0..3 {
        rig.rt.update(|s, _| {
            s.model.now += 60_000;
            s.wake_for_poll();
        });
        rig.settle();
    }
    assert_eq!(of_a_session(), Vec::<Value>::new());
    assert_eq!(a.script.sent(), sent);
    draws_no_frame(&mut rig);
}

/// A turn that ends has the panes of Magic Context read again, and leaves
/// the stored steps as they are.
#[test]
fn a_turn_that_ends_reads_no_steps_again() {
    let body = column(vec![
        (Node::pane(46, Component::Cache), Extent::Px(48.)),
        (
            row(vec![
                (Node::pane(40, Component::Chat), Extent::Fr(2.)),
                (Node::pane(42, Component::Breakdown), Extent::Fr(1.)),
            ]),
            Extent::Fr(1.),
        ),
    ]);
    let (mut rig, a) = ready(Runner::OpenCode, body);
    press_row(&mut rig, &a, Runner::OpenCode);
    rig.until("the steps drawn", drawn_steps);
    rig.settle();
    let names = |a: &Recorder| -> Vec<String> {
        let mut names: Vec<String> = asked(a).into_iter().map(|(name, _)| name).collect();
        names.sort();
        names
    };
    assert_eq!(names(&a), [BREAKDOWN, STEPS]);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/phone-reader-quick-session-v2/opencode2-03-watch-transcript-01.json");
    let mut frame: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    frame["turnEnds"] = json!([frame["newTurns"][1]["messageId"]]);
    a.frame("session.transcript_watch", &frame);
    let mut after = Vec::new();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while after.is_empty() && std::time::Instant::now() < deadline {
        rig.settle();
        after.extend(names(&a));
    }
    rig.settle();
    after.extend(names(&a));
    assert_eq!(after, [BREAKDOWN]);
}

/// A Model Runner session has no stored steps, and a page without a Cache
/// gives no session one. Neither visit gets one later, whatever the page
/// does, shown or behind Back; one begun after that does.
#[test]
fn a_visit_begun_without_a_cache_never_gets_one() {
    let (mut rig, a) = ready(Runner::ModelRunner, strip_over_chat());
    let lists = a.script.lists();
    press_row(&mut rig, &a, Runner::ModelRunner);
    assert_eq!(visit(&rig.rt).cache(), CachePanes::LeftOut);
    assert!(!has_cache(&rig));
    assert_eq!(reads(&mut rig, &a), 0);
    assert_eq!(a.script.lists(), lists);

    let without = || {
        row(vec![
            (Node::pane(40, Component::Chat), Extent::Fr(1.)),
            (Node::pane(42, Component::Breakdown), Extent::Fr(1.)),
        ])
    };
    let put_cache = |root: &mut Node| {
        let Node::Group { root, .. } = root else {
            panic!("the page is one group");
        };
        **root = strip_over_chat();
    };
    for behind_back in [false, true] {
        let (mut rig, a) = ready(Runner::OpenCode, without());
        also_listed(&mut rig, &a, 1, second_row());
        let lists = a.script.lists();
        press_row(&mut rig, &a, Runner::OpenCode);
        assert_eq!(visit(&rig.rt).cache(), CachePanes::LeftOut);
        if behind_back {
            open(&mut rig, &a, "qs_b");
        }
        elsewhere(&mut rig, put_cache);
        rig.frames(2);
        if behind_back {
            queue_again(&a);
            back(&mut rig.rt);
        }
        rig.settle();
        assert!(!has_cache(&rig), "behind Back {behind_back}");
        // The app's default page has a Cache too.
        elsewhere(&mut rig, take_chats_out);
        rig.settle();
        assert!(!has_cache(&rig), "behind Back {behind_back}: by default");
        assert_eq!(reads(&mut rig, &a), 0);
        assert_eq!(a.script.lists(), lists);

        elsewhere(&mut rig, put_cache);
        rig.rt.update(|s, _| area::leave(s, FIRST));
        rig.frames(2);
        press_again(&mut rig, &a);
        rig.until("the steps drawn", drawn_steps);
        assert_eq!(reads(&mut rig, &a), 1);
    }
}

/// While the whole list isn't read, the pane keeps its room and says so, and
/// nothing is asked. The rest of the list then settles it: with no other
/// session of those steps it reads them where it stands. A list that fails
/// leaves it as it was.
#[test]
fn the_pane_waits_for_the_whole_list_and_a_list_that_fails_changes_nothing() {
    for fails in [false, true] {
        let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
        let rest = if fails {
            json!({"result": {}})
        } else {
            page(&[], None)
        };
        let second = in_two_pages(&mut rig, &a, &[own_row()], rest);
        show(&mut rig, &a, "qs_a");
        let (at, pane) = (visit(&rig.rt).at(), cache(&rig));
        let room = rect_of(&rig.rt, &pane_key(pane));
        assert_eq!(visit(&rig.rt).cache(), CachePanes::Undecided);
        assert!(drawn_text(&rig.rt, CACHE_UNAVAILABLE));
        assert_eq!(reads(&mut rig, &a), 0);

        second.send(()).unwrap();
        if fails {
            rig.settle();
            assert_eq!(visit(&rig.rt).cache(), CachePanes::Undecided);
            assert!(drawn_text(&rig.rt, CACHE_UNAVAILABLE));
            assert_eq!(reads(&mut rig, &a), 0);
        } else {
            rig.until("the steps drawn", drawn_steps);
            assert_eq!(reads(&mut rig, &a), 1);
        }
        assert_eq!(visit(&rig.rt).at(), at, "fails {fails}: the panes moved");
        assert_eq!(rect_of(&rig.rt, &pane_key(pane)), room);
    }
}

/// A list of one project's sessions, read whole and naming the session, is
/// not the whole list: the visit takes that for itself, and only it settles
/// the pane.
#[test]
fn a_list_of_one_project_settles_nothing() {
    let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
    press_switch(&mut rig, FONSOS);
    rig.until("the rail's list let go", |_| a.open_watches() == 0);
    let filtered = std::rc::Rc::new(std::cell::Cell::new(None));
    let held = filtered.clone();
    rig.with_engine(move |engine| {
        held.set(Some(engine.acquire(&key(A), Some("proj_example".into()))));
    });
    rig.until("the project's list read", |rig| {
        let consumer = filtered.get().unwrap();
        rig.host().engine().status(consumer)
            == Some(alfonso_core::panes::quick_sessions::ScopeStatus::Complete)
    });
    let whole = a.hold_next("session.list");
    show(&mut rig, &a, "qs_a");
    rig.settle();
    let filters: Vec<bool> = a
        .script
        .list_params()
        .iter()
        .map(|params| params["project_id"].is_string())
        .collect();
    assert_eq!(filters[filters.len() - 2..], [true, false]);
    assert_eq!(visit(&rig.rt).cache(), CachePanes::Undecided);
    assert!(drawn_text(&rig.rt, CACHE_UNAVAILABLE));
    assert_eq!(reads(&mut rig, &a), 0);
    whole.send(()).unwrap();
    rig.until("the steps drawn", drawn_steps);
    assert_eq!(reads(&mut rig, &a), 1);
}

/// Another session of that computer's with the same stored steps: the pane
/// goes, the Chat takes its room, once, and nothing is asked. The same
/// session on another computer is no such session.
#[test]
fn a_second_session_with_the_same_steps_leaves_the_cache_out() {
    let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
    also_listed(&mut rig, &a, 1, same_steps_row("qs_older"));
    press_row(&mut rig, &a, Runner::OpenCode);
    assert_eq!(visit(&rig.rt).cache(), CachePanes::LeftOut);
    assert!(!has_cache(&rig));
    let (at, chat) = (visit(&rig.rt).at(), super::pane(&rig.rt));
    let room = rect_of(&rig.rt, &pane_key(chat));
    assert_eq!(reads(&mut rig, &a), 0);
    // The other goes, and this visit stays as it is.
    a.script.set_rows(vec![own_row()]);
    a.notice(&json!({"version": 2, "changed": [], "deleted": ["qs_older"]}));
    rig.until("the other gone", |rig| rig.rows(1, A) == ["qs_a"]);
    rig.settle();
    assert_eq!(visit(&rig.rt).at(), at);
    assert_eq!(rect_of(&rig.rt, &pane_key(chat)), room);
    assert_eq!(reads(&mut rig, &a), 0);

    let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
    let b = rig.pair("fb", B);
    b.script.set_rows(vec![row_of(
        Runner::OpenCode.receipt(),
        B,
        "Laptop",
        "qs_there",
    )]);
    rig.until("Laptop's row listed", |rig| rig.rows(1, B) == ["qs_there"]);
    press_row(&mut rig, &a, Runner::OpenCode);
    rig.until("the steps drawn", drawn_steps);
    assert_eq!((reads(&mut rig, &a), asked(&b).len()), (1, 0));
}

/// An Alfonso held on the session's computer, whose own session there isn't
/// known, could be in that very one. At home on this computer in a session
/// of that name, it isn't in the way.
#[test]
fn an_alfonso_on_the_sessions_computer_may_be_in_the_way() {
    for there in [true, false] {
        let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
        let session = own_row()["session"].clone();
        rig.rt.update(move |s, _| {
            let agent = s.model.agents[1].id.clone();
            if there {
                let place = crate::source::reach::tests::elsewhere(&agent, A, "Studio");
                s.data.places.by_agent.insert(agent, place);
            } else {
                use alfonso_core::wire::residence::Update;
                let home = json!({"harness": "opencode2", "session": session, "state": "active"});
                let row = json!({"agentId": agent, "activity": "idle", "residence": home});
                let notice = json!({
                    "kind": "changes", "cursor": "test:2", "final": true, "agents": [row],
                });
                s.data.apply_residences(Update::Notice(
                    alfonso_core::wire::residence::notice_for_tests(notice.to_string().as_bytes()),
                ));
            }
        });
        rig.settle();
        asked(&a);
        press_row(&mut rig, &a, Runner::OpenCode);
        rig.settle();
        assert_eq!(has_cache(&rig), !there);
        let steps = asked(&a).iter().filter(|(name, _)| name == STEPS).count();
        assert_eq!(steps, usize::from(!there), "there {there}");
    }
}

/// Once the pane stays, another session with those steps takes them out of
/// it, but not its room: it says so, asks for nothing, and drops the answer
/// still on its way. With the other gone, the steps are asked for afresh.
#[test]
fn steps_that_may_be_anothers_go_and_are_asked_for_again_once_they_are_not() {
    for late in [false, true] {
        let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
        let held = late.then(|| a.hold_next(STEPS));
        press_row(&mut rig, &a, Runner::OpenCode);
        if late {
            assert!(drawn_text(&rig.rt, READING));
        } else {
            rig.until("the steps drawn", drawn_steps);
        }
        assert_eq!(reads(&mut rig, &a), 1);
        let (at, pane) = (visit(&rig.rt).at(), cache(&rig));
        let room = rect_of(&rig.rt, &pane_key(pane));

        also_listed(&mut rig, &a, 1, same_steps_row("qs_older"));
        if let Some(held) = held {
            held.send(()).unwrap();
        }
        rig.settle();
        assert!(!drawn_steps(&rig), "late {late}");
        assert!(drawn_text(&rig.rt, CACHE_UNAVAILABLE));
        assert_eq!(reads(&mut rig, &a), 0);
        assert_eq!(visit(&rig.rt).at(), at, "the panes moved");
        assert_eq!(rect_of(&rig.rt, &pane_key(pane)), room);

        a.script.set_rows(vec![own_row()]);
        a.notice(&json!({"version": 2, "changed": [], "deleted": ["qs_older"]}));
        rig.until("the steps drawn again", drawn_steps);
        assert_eq!(reads(&mut rig, &a), 1);
        assert_eq!(visit(&rig.rt).at(), at);
    }
}

/// The computer's watch ends: nothing proves the row any more, so the steps
/// go at once and the pane keeps its room. A new watch, and the whole list
/// read under it, has them asked for again. The answer to the first request
/// comes after all that and is dropped.
#[test]
fn a_computer_lost_and_found_has_the_steps_asked_for_again_in_the_same_room() {
    let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
    let late = a.hold_next(STEPS);
    press_row(&mut rig, &a, Runner::OpenCode);
    assert_eq!(reads(&mut rig, &a), 1);
    let (at, pane) = (visit(&rig.rt).at(), cache(&rig));
    let room = rect_of(&rig.rt, &pane_key(pane));
    let named = identity(&rig.rt);

    a.end_watch();
    rig.until("the row no longer proved", |rig| identity(&rig.rt) != named);
    late.send(()).unwrap();
    rig.frames(3);
    assert!(!drawn_steps(&rig));
    assert!(drawn_text(&rig.rt, UNAVAILABLE));
    assert_eq!(visit(&rig.rt).at(), at);
    assert_eq!(rect_of(&rig.rt, &pane_key(pane)), room);

    queue_again(&a);
    rig.until("the steps drawn", drawn_steps);
    assert_eq!(reads(&mut rig, &a), 1);
    assert_eq!(visit(&rig.rt).at(), at);
    assert_eq!(rect_of(&rig.rt, &pane_key(pane)), room);
}

/// The first thing the whole list says is that another session has those
/// steps: the pane goes from under the person. Zoomed to it, with the
/// keyboard in it, they are back at the panes with the keyboard in the
/// Chat's, whose header names the session again. In the message box, the
/// keyboard stays there. A menu over a pane closes.
#[test]
fn a_cache_that_goes_gives_the_chat_its_name_and_keyboard_and_leaves_other_focus() {
    for inside in [true, false] {
        let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
        let rest = page(&[same_steps_row("qs_older")], None);
        let second = in_two_pages(&mut rig, &a, &[own_row()], rest);
        let chat = show(&mut rig, &a, "qs_a");
        let (at, pane) = (visit(&rig.rt).at(), cache(&rig));
        let before = if inside {
            toggle_zoom(&mut rig, pane);
            focus(&mut rig.rt, &pane_key(pane));
            assert_eq!(visit(&rig.rt).focused(), Some(pane));
            pane_key(super::pane(&rig.rt))
        } else {
            let field = field(&rig.rt, &chat);
            focus(&mut rig.rt, &field);
            let [x, y, _, _] = rect_of(&rig.rt, &sheet(&rig.rt)).unwrap();
            menus::secondary(&mut rig.rt, [x + 8., y + 12., 0., 0.]);
            assert_eq!(menus::labels(&rig.rt), ["Zoom"]);
            field
        };

        second.send(()).unwrap();
        rig.until("the pane gone", |rig| !has_cache(rig));
        rig.frames(3);
        let visit = visit(&rig.rt);
        assert_eq!((visit.zoomed(), visit.cache()), (None, CachePanes::LeftOut));
        assert_eq!(visit.named_in(), visit.chat_pane());
        assert_ne!(visit.at(), at);
        assert!(rig.rt.state.windows.first().menu.is_none());
        if inside {
            assert_eq!(focused(&rig.rt), Some(before));
        }
        let [x, y, w, _] = rect_of(&rig.rt, &sheet(&rig.rt)).unwrap();
        let name = element(&rig.rt, crate::chat::quick::IDENTITY).unwrap().rect;
        assert!(
            name[0] > x && name[0] < x + w && name[1] - y < 32.,
            "{name:?}"
        );
        // Once: later news of the list moves nothing.
        let at = visit.at();
        a.notice(&json!({"version": 3, "changed": ["qs_a"]}));
        assert_eq!(reads(&mut rig, &a), 0);
        assert_eq!(super::visit(&rig.rt).at(), at);
    }
}

/// The same while the session is behind Back: its panes close up there, and
/// the keyboard stays in the box of the session shown now.
#[test]
fn a_cache_that_goes_behind_back_moves_nothing_in_sight() {
    let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
    also_listed(&mut rig, &a, 1, second_row());
    let rest = page(&[same_steps_row("qs_older")], None);
    let second = in_two_pages(&mut rig, &a, &[own_row(), second_row()], rest);
    show(&mut rig, &a, "qs_a");
    let pane = cache(&rig);
    toggle_zoom(&mut rig, pane);
    focus(&mut rig.rt, &pane_key(pane));
    let first = visit(&rig.rt).serial();

    queue_chat(&a, Runner::ModelRunner, Archive::ChatV2);
    rig.rt.update(|s, _| {
        assert!(area::open_chat(s, FIRST, &row_key(A, "qs_b")));
    });
    let other = shown(&rig).unwrap();
    until_details(&mut rig, &other);
    let field = field(&rig.rt, &other);
    focus(&mut rig.rt, &field);
    let (at, focus_before) = (visit(&rig.rt).at(), focused(&rig.rt));
    assert!(focus_before.is_some());

    second.send(()).unwrap();
    let settled = |rig: &Rig| {
        let mut visits = area::visits(&rig.rt.state, FIRST);
        let left = visits.find(|visit| visit.serial() == first).unwrap();
        (
            left.cache(),
            left.zoomed(),
            left.last_focused() == Some(left.chat_pane()),
        )
    };
    rig.until("the visit behind Back settled", |rig| {
        settled(rig).0 == CachePanes::LeftOut
    });
    rig.frames(3);
    assert_eq!(settled(&rig), (CachePanes::LeftOut, None, true));
    assert_eq!(visit(&rig.rt).at(), at);
    assert_eq!(focused(&rig.rt), focus_before);

    queue_again(&a);
    back(&mut rig.rt);
    assert_eq!(visit(&rig.rt).serial(), first);
    assert!(!has_cache(&rig));
    assert_eq!(focused(&rig.rt), Some(sheet(&rig.rt)));
    assert_eq!(reads(&mut rig, &a), 0);
}

/// With room for it, the pane draws the chart and the turns under it from
/// the stored steps alone: measured against the tallest prompt, with no
/// window and no threshold. A press on a bar opens its turn and the arrows
/// go on from there, asking for nothing. Back finds the pick and the open
/// turn, and another window's pane has neither.
#[test]
fn a_tall_cache_draws_the_stored_steps_and_its_picks_are_the_visits_own() {
    let (mut rig, a) = ready(Runner::OpenCode, beside_chat());
    also_listed(&mut rig, &a, 1, second_row());
    let chat = press_row(&mut rig, &a, Runner::OpenCode);
    rig.until("the steps drawn", drawn_steps);
    let pane = cache(&rig);
    let has = |rig: &Rig, part: &str| element(&rig.rt, &format!("cache-{pane}-{part}")).is_some();
    assert!(has(&rig, "full") && has(&rig, "plot") && has(&rig, "turns"));
    assert!(!has(&rig, "window") && !has(&rig, "threshold"));
    // The tallest prompt is the axis' top.
    assert!(drawn_text(&rig.rt, "32k"), "{:?}", drawn_texts(&rig.rt));
    assert_eq!(reads(&mut rig, &a), 1);

    let second = step(&rig, "plot-step", 2);
    click_key(&mut rig.rt, &second);
    let opened = |rig: &Rig, place| element(&rig.rt, &step(rig, "step", place)).is_some();
    assert!(opened(&rig, 2), "the bar's turn didn't open");
    assert_eq!(focused(&rig.rt), Some(pane_key(pane)));
    rig.rt.key(KeyEvent {
        key: Key::Left,
        mods: Mods::default(),
    });
    rig.frames(3);
    assert!(opened(&rig, 1));
    // An Alfonso's pick is another: nothing here is kept under a session.
    let rig_state = &rig.rt.state;
    assert!(rig_state.model.turns(chat.session()).is_empty());
    assert_eq!(asked(&a), []);

    rig.rt.update(|s, _| {
        s.open_test_window("w2");
        let w2 = s.windows.id(Some("w2")).unwrap();
        assert!(area::open_chat(s, w2, &row_key(A, "qs_a")));
    });
    rig.settle();
    open(&mut rig, &a, "qs_b");
    queue_again(&a);
    super::super::entry::history_back(&mut rig.rt);
    rig.frames(4);
    assert_eq!(cache(&rig), pane);
    assert!(opened(&rig, 1) && opened(&rig, 2), "Back lost the pick");
    asked(&a);

    // Leaving for good lets go of it.
    rig.rt.update(|s, _| area::leave(s, FIRST));
    rig.frames(2);
    press_again(&mut rig, &a);
    rig.until("the steps drawn", drawn_steps);
    let fresh = cache(&rig);
    assert_ne!(fresh, pane);
    assert!(!opened(&rig, 1));
}

/// Zoomed to, a strip has the whole room and draws the chart too, and its
/// header names the session. In a window so low that the pane would be a
/// strip, it keeps the header and what a card shows, all of it inside.
#[test]
fn a_strip_zoomed_to_draws_the_chart_under_the_sessions_name() {
    let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
    press_row(&mut rig, &a, Runner::OpenCode);
    rig.until("the steps drawn", drawn_steps);
    assert_eq!(reads(&mut rig, &a), 1);
    let pane = cache(&rig);
    toggle_zoom(&mut rig, pane);
    assert!(element(&rig.rt, &format!("cache-{pane}-full")).is_some());
    assert!(element(&rig.rt, &format!("cache-{pane}-window")).is_none());
    let [x, y, w, _] = rect_of(&rig.rt, &pane_key(pane)).unwrap();
    let name = element(&rig.rt, crate::chat::quick::IDENTITY).unwrap().rect;
    assert!(
        name[0] > x && name[0] < x + w && name[1] - y < 32.,
        "{name:?}"
    );
    rig.rt.set_viewport((1280., 164.), 1.);
    rig.frames(4);
    let [_, y, _, h] = rect_of(&rig.rt, &pane_key(pane)).unwrap();
    assert!(h > 72. && h < 92., "the pane is {h} high");
    assert!(element(&rig.rt, &format!("cache-{pane}-card")).is_some());
    assert!(element(&rig.rt, crate::chat::quick::IDENTITY).is_some());
    let [_, top, _, side] = rect_of(&rig.rt, &step(&rig, "plot-step", 3)).unwrap();
    assert!(
        top > y + 32. && top + side <= y + h,
        "{top} + {side} in {y} + {h}"
    );
    // It was in sight all along.
    assert_eq!(reads(&mut rig, &a), 0);
}

/// A pane of tabs keeps its header over a strip, at the least height such a
/// pane is drawn in: the squares stand under it, inside the pane.
#[test]
fn a_strip_under_tabs_fits_the_height_its_header_leaves() {
    let body = column(vec![
        (
            tabbed(46, &[Component::Cache, Component::Context]),
            Extent::Px(80.),
        ),
        (Node::pane(40, Component::Chat), Extent::Fr(1.)),
    ]);
    let (mut rig, a) = ready(Runner::OpenCode, body);
    press_row(&mut rig, &a, Runner::OpenCode);
    rig.until("the steps drawn", drawn_steps);
    let pane = cache(&rig);
    let sheet = rect_of(&rig.rt, &pane_key(pane)).unwrap();
    assert_eq!(sheet[3], 72., "the least a pane with tabs is drawn in");
    let strip = rect_of(&rig.rt, &format!("cache-{pane}-strip")).unwrap();
    assert_eq!(strip[1], sheet[1] + 1. + alfonso_core::views::PANE_HEADER);
    let bottom = sheet[1] + sheet[3] - 1.;
    assert!(strip[1] + strip[3] <= bottom);
    let squares: Vec<[f32; 4]> = (1..=3)
        .map(|place| rect_of(&rig.rt, &step(&rig, "plot-step", place)).unwrap())
        .collect();
    for square in &squares {
        assert!(square[1] >= strip[1] + 10. - 0.5, "{square:?} in {strip:?}");
        assert!(square[1] + square[3] <= bottom - 10. + 0.5, "{square:?}");
    }
    // `t` shows the next tab, and the steps are let go of with the pane.
    focus(&mut rig.rt, &pane_key(pane));
    asked(&a);
    rig.rt.key(KeyEvent {
        key: Key::Text("t".into()),
        mods: Mods::default(),
    });
    rig.frames(3);
    assert!(visit(&rig.rt).shows(pane, Component::Context));
    assert_eq!(reads(&mut rig, &a), 0);
}

/// A session just made by its first message is no row of the list yet, only
/// of the answer that made it. With the rest of the list read whole, that is
/// every session there is, so its Cache keeps its room, and reads the steps
/// once a page of the list proves the row. A session shown from such a row
/// otherwise has no Cache, nor has one whose steps another session has.
#[test]
fn a_session_just_made_keeps_its_cache_until_the_list_names_it() {
    for (made_here, contested) in [(true, false), (false, false), (true, true)] {
        let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
        if contested {
            let mut other = same_steps_row("qs_older");
            other["session"] = json!("a-new-session");
            also_listed(&mut rig, &a, 1, other);
        }
        let row = first_message(&mut rig, Runner::OpenCode);
        queue_chat(&a, Runner::OpenCode, Archive::ChatV2);
        rig.rt.update(move |s, _| {
            assert!(area::open_chat(s, FIRST, &row_key(A, "qs_new")));
            area::change(s, FIRST, |visit| {
                visit.made_here = made_here;
                false
            });
        });
        rig.settle();
        let keeps = made_here && !contested;
        assert_eq!(has_cache(&rig), keeps, "{made_here} {contested}");
        assert_eq!(reads(&mut rig, &a), 0);
        if !keeps {
            continue;
        }
        assert!(drawn_text(&rig.rt, UNAVAILABLE));
        let at = visit(&rig.rt).at();
        a.script.add_row(row);
        a.notice(&json!({"version": 1, "changed": ["qs_new"]}));
        rig.until("the steps drawn", drawn_steps);
        assert_eq!(reads(&mut rig, &a), 1);
        assert_eq!(visit(&rig.rt).at(), at);
    }
}

/// A read with no steps, and one that is refused, say so in the pane.
#[test]
fn a_session_with_no_steps_and_a_refused_read_say_so() {
    let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
    a.script.queue_refusal(STEPS, "unknown_harness");
    press_row(&mut rig, &a, Runner::OpenCode);
    rig.until("the refusal", |rig| {
        drawn_texts(&rig.rt)
            .iter()
            .any(|words| words.starts_with("Spending Tracker"))
    });
    assert_eq!(reads(&mut rig, &a), 1, "a refusal was asked about again");

    let (mut rig, a) = ready(Runner::OpenCode, strip_over_chat());
    a.script.serve(STEPS, |params| {
        let mut reply = steps(params);
        reply["result"]["steps"] = json!([]);
        reply
    });
    press_row(&mut rig, &a, Runner::OpenCode);
    until_drawn(&mut rig, "No model steps recorded for this session yet.");
    let pane = cache(&rig);
    toggle_zoom(&mut rig, pane);
    let tall = "Each step this session\u{2019}s model takes shows here, with how much of its \
                prompt came from the cache.";
    assert!(
        drawn_texts(&rig.rt)
            .iter()
            .any(|words| words.contains(tall)),
        "{:?}",
        drawn_texts(&rig.rt)
    );
}

/// Back finds the turns under the chart scrolled as far down as they were.
#[test]
fn back_finds_the_turns_scrolled_where_they_were() {
    let (mut rig, a) = ready(Runner::OpenCode, beside_chat());
    also_listed(&mut rig, &a, 1, second_row());
    a.script.serve(STEPS, |params| {
        let mut reply = steps(params);
        let one = reply["result"]["steps"][1].clone();
        let many = (1..=60).map(|at| {
            let mut row = one.clone();
            row["step_ref"] = json!(format!("step-{at}"));
            row["occurred_at_ms"] = json!(one["occurred_at_ms"].as_u64().unwrap() + at);
            row
        });
        reply["result"]["steps"] = many.collect();
        reply
    });
    press_row(&mut rig, &a, Runner::OpenCode);
    rig.until("the steps drawn", drawn_steps);
    let pane = cache(&rig);
    let turn = |rig: &Rig| rect_of(&rig.rt, &step(rig, "turn", 55)).map(|at| at[1]);
    let before = turn(&rig).expect("a turn near the newest");
    let [x, y, w, h] = rect_of(&rig.rt, &format!("cache-{pane}-turns")).unwrap();
    rig.rt.wheel(x + w / 2., y + h / 2., -90.);
    rig.frames(4);
    let scrolled = turn(&rig).expect("still laid out");
    assert!(
        (before - scrolled - 90.).abs() < 1.,
        "{before} to {scrolled}"
    );

    open(&mut rig, &a, "qs_b");
    queue_again(&a);
    super::super::entry::history_back(&mut rig.rt);
    rig.frames(5);
    assert_eq!(cache(&rig), pane);
    assert_eq!(turn(&rig), Some(scrolled));
}
