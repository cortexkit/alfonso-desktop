//! The directory of computers and its watch, played with recorded replies:
//! notices are put in as the watch would deliver them, numbered as the
//! watch counts them, and each read sent is recorded.

use std::sync::Mutex;

use alfonso_core::wire::Op;
use serde_json::Value;

use super::*;

const HERE: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

pub(super) fn link(s: &App, epoch: Option<u64>) -> Option<Link> {
    Shown::peek(&s.data.project_computers).calls.as_ref()?;
    Some(Link::Test(epoch))
}

pub(super) fn read(s: &mut App, generation: u64, number: u64, request: wire_projects::Request) {
    let call = Shown::peek(&s.data.project_computers)
        .calls
        .as_ref()
        .expect("a test link answers directory requests");
    let answer = answer(call(request));
    push(&mut s.data, Event::Directory(generation, number, answer));
    s.wake_for_poll();
}

fn recorded(text: &str) -> Value {
    let rows: Vec<Value> = serde_json::from_str(text).unwrap();
    rows.into_iter().next().unwrap()
}

fn fleet() -> Value {
    recorded(include_str!(
        "../../../fixtures/project-computers-v1/fleet-v1.1.json"
    ))
}

fn old_member() -> Value {
    recorded(include_str!(
        "../../../fixtures/project-computers-v1/old-member-v1.1.json"
    ))
}

/// A directory from before Fonsos and Projects identified the serving
/// computer in `thisComputer`.
fn before_this_computer() -> Value {
    recorded(include_str!(
        "../../../fixtures/project-computers-v1/fleet.json"
    ))
}

/// What the recorded daemon answers next.
enum Next {
    Reply(Value),
    Refusal(&'static str),
}

struct Play {
    app: App,
    next: Arc<Mutex<Next>>,
    asked: Arc<Mutex<Vec<Op>>>,
}

impl Play {
    fn new() -> Self {
        let mut app = App::with_config(
            crate::state::Options {
                sample: true,
                ..Default::default()
            },
            None,
            true,
        );
        let next = Arc::new(Mutex::new(Next::Reply(fleet())));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (answers, record) = (next.clone(), asked.clone());
        Shown::quiet(&mut app.data.project_computers).calls = Some(Arc::new(move |request| {
            record.lock().unwrap().push(request.op());
            assert_eq!(request.params(), &serde_json::json!({}));
            match &*answers.lock().unwrap() {
                Next::Reply(record) => {
                    assert_eq!(request.op().name(), record["op"]);
                    Ok(serde_json::to_vec(&record["reply"]).unwrap())
                }
                Next::Refusal(code) => Err(CallError::Module(
                    serde_json::from_value(serde_json::json!({"code": code, "message": ""}))
                        .unwrap(),
                )),
            }
        }));
        Self { app, next, asked }
    }

    fn answer(&self, next: Next) {
        *self.next.lock().unwrap() = next;
    }

    fn held(&self) -> &Held {
        Shown::peek(&self.app.data.project_computers)
    }

    /// The window's poll with a page in sight or not.
    fn step(&mut self, sight: bool) -> bool {
        sync(&mut self.app, sight);
        let changed = arrivals(&mut self.app);
        want(&mut self.app, BTreeMap::new(), BTreeSet::new());
        changed
    }

    /// The watch hears a notice: counted where it is heard, then queued.
    fn notice(&mut self) {
        let directory = &self.held().directory;
        let number = directory.heard.fetch_add(1, Ordering::SeqCst) + 1;
        let generation = directory.generation;
        self.queue(Event::Notice(generation, number));
    }

    fn pause(&mut self) {
        let generation = self.held().directory.generation;
        self.queue(Event::Paused(generation));
    }

    fn queue(&mut self, event: Event) {
        push(&mut self.app.data, event);
    }

    /// Takes the answers queued and not applied yet, to deliver later.
    fn hold_answers(&mut self) -> Vec<Event> {
        std::mem::take(&mut Shown::quiet(&mut self.app.data.project_computers).events)
    }

    fn reads(&self) -> usize {
        self.asked.lock().unwrap().len()
    }
}

#[test]
fn local_approval_directory_proof_excludes_cached_and_pending_answers() {
    use crate::source::catalog_reads::{self, Wanted};

    let mut play = Play::new();
    Shown::quiet(&mut play.app.data.cloud_catalog).calls = Some(Arc::new(|request| {
        assert_eq!(request.op(), Op::CatalogInstalled);
        Ok(br#"{"result":{"packages":[]}}"#.to_vec())
    }));
    let watch = |app: &mut App| {
        let wanted = Wanted {
            visible: true,
            catalog: true,
            ..Wanted::default()
        };
        catalog_reads::poll(app, wanted, Vec::new(), &[]);
        catalog_reads::installed_watch_for_test(app);
        catalog_reads::poll(app, wanted, Vec::new(), &[]);
    };
    play.app.data.sign_ins_transport_epoch = Some(1);
    watch(&mut play.app);
    play.step(true);
    play.step(true);
    let first = approval_origin(&play.app.data).unwrap();
    assert_eq!(first.computer.as_deref(), Some(HERE));
    assert!(first.service.is_some());

    play.notice();
    play.notice();
    assert_eq!(approval_origin(&play.app.data).unwrap().computer, None);
    play.step(true);
    let old = play.hold_answers();
    assert_eq!(old.len(), 1);
    assert_eq!(play.reads(), 2);

    play.app.data.sign_ins_transport_epoch = Some(2);
    watch(&mut play.app);
    assert_eq!(approval_origin(&play.app.data).unwrap().computer, None);
    for event in old {
        play.queue(event);
    }
    play.step(true);
    let no_proof = approval_origin(&play.app.data).unwrap();
    assert_eq!(
        no_proof.computer, None,
        "old outstanding answer became proof"
    );
    assert!(!first.same_computer(&no_proof));
    assert_eq!(play.reads(), 3);
    play.step(true);
    let fresh = approval_origin(&play.app.data).unwrap();
    assert_eq!(fresh.computer.as_deref(), Some(HERE));
    assert!(first.same_computer(&fresh));
    assert!(!first.uninterrupted_with(&fresh));
    assert_eq!(*play.asked.lock().unwrap(), [Op::ProjectComputers; 3]);
}

#[test]
fn scene_inventory_cannot_replace_the_account_before_a_live_window_connects() {
    let mut app = App::with_config(crate::state::Options::default(), None, true);
    // The drawing can change the model, not whether the app will connect.
    *app.model = alfonso_core::model::Model::sample(0);
    assert!(app.sample() && app.live.is_none());
    let revision = app.data.links.revision();
    let locations = computers::locations(&serde_json::to_vec(&fleet()["reply"]).unwrap()).unwrap();
    scene(
        &mut app,
        locations,
        &[("shop", "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb", true)],
        [],
    );
    assert_eq!(app.data.links.revision(), revision);
    assert!(app.data.links.paired_entries().is_empty());
    assert!(app.data.computer_bindings.get("shop").is_none());
    assert!(app.data.project_computers.directory().is_none());
}

#[test]
fn scene_listings_survive_the_first_poll_without_opening_a_live_connection() {
    use alfonso_core::wire::bindings::LinkAnswer;
    use alfonso_core::wire::conn::{CancelWrite, PairedError};
    use std::task::{Context, Poll, Waker};
    use std::time::Duration;

    let mut app = App::with_config(
        crate::state::Options {
            sample: true,
            ..Default::default()
        },
        None,
        true,
    );
    let first = "bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
    let second = "cccccccccccccccccccccccccccccccc";
    let away = "dddddddddddddddddddddddddddddddd";
    let locations = computers::locations(&serde_json::to_vec(&fleet()["reply"]).unwrap()).unwrap();
    scene(
        &mut app,
        locations.clone(),
        &[
            ("shop", first, true),
            ("shed", second, true),
            ("away", away, false),
        ],
        [
            (first.to_owned(), Listing::default()),
            (second.to_owned(), Listing::default()),
        ],
    );
    sync(&mut app, true);
    want(
        &mut app,
        BTreeMap::from([
            (first.to_owned(), "shop".into()),
            (second.to_owned(), "shed".into()),
        ]),
        BTreeSet::from(["shop".into(), "shed".into()]),
    );
    assert!(app.live.is_none());
    let held = &app.data.project_computers;
    assert_eq!(held.current_directory(), Some(&locations));
    assert_eq!(held.this_computer(), Some(HERE));
    assert!(held.directory.watch.is_none());
    assert!(held.directory.out.is_none());
    assert_eq!(held.last_read(), 2);
    assert!(matches!(
        app.data.links.link_for("away"),
        LinkAnswer::NotYet
    ));
    assert!(matches!(held.folders(away), Folders::Unknown));
    for (fingerprint, machine) in [("shop", first), ("shed", second)] {
        assert_eq!(listing_offer(&app.data, fingerprint), Offer::Shared);
        assert_eq!(held.current(machine), Some(&Listing::default()));
        let LinkAnswer::Ready(link) = app.data.links.link_for(fingerprint) else {
            panic!("a sample computer should have a link");
        };
        let cancel = CancelWrite::default();
        let mut cx = Context::from_waker(Waker::noop());
        assert!(matches!(
            link.call("example", Vec::new(), Duration::ZERO)
                .as_mut()
                .poll(&mut cx),
            Poll::Ready(Err(PairedError::NotSent(_)))
        ));
        assert!(matches!(
            link.change(
                "example",
                alfonso_core::wire::ChangeOrder::InTurn,
                Vec::new(),
                None,
                Duration::ZERO,
                &cancel
            )
            .as_mut()
            .poll(&mut cx),
            Poll::Ready(Err(PairedError::NotSent(_)))
        ));
    }
}

#[test]
fn a_reopened_notice_after_the_opening_reply_but_before_any_notice_reads_again() {
    let mut play = Play::new();
    play.step(true);
    play.step(true);
    assert!(play.held().current_directory().is_some());
    assert_eq!(play.reads(), 1);
    play.pause();
    play.step(true);
    assert!(play.held().current_directory().is_none());
    assert_eq!(play.reads(), 1);
    play.answer(Next::Reply(old_member()));
    play.notice();
    play.step(true);
    assert_eq!(
        play.reads(),
        2,
        "the new stream's first notice is not covered by the old stream's opening read"
    );
    play.step(true);
    assert!(play.held().current_directory().unwrap().projects.is_empty());
    assert_eq!(play.reads(), 2);
}

#[test]
fn a_page_coming_into_sight_reads_the_directory_once_and_its_first_notice_is_covered() {
    let mut play = Play::new();
    play.step(false);
    assert_eq!(play.reads(), 0, "nothing is read while no page is in sight");
    play.step(true);
    assert_eq!(play.reads(), 1);
    assert!(play.step(true), "the answer shows");
    assert_eq!(play.held().this_computer(), Some(HERE));
    assert!(play.held().current_directory().is_some());
    // The watch's first notice says what the opening read already read.
    play.notice();
    assert!(!play.step(true));
    play.step(true);
    assert_eq!(play.reads(), 1);
    assert!(play.held().current_directory().is_some());
    // Frames that change nothing read nothing.
    for _ in 0..5 {
        play.step(true);
    }
    assert_eq!(play.reads(), 1);
}

#[test]
fn each_newer_notice_reads_once_and_one_heard_before_a_read_began_needs_none() {
    let mut play = Play::new();
    play.step(true);
    play.step(true);
    play.notice();
    play.step(true);
    assert_eq!(play.reads(), 1);

    // A newer notice: the directory is out of date until its read answers.
    play.notice();
    play.step(true);
    assert_eq!(play.reads(), 2);
    assert!(play.held().current_directory().is_none());
    play.step(true);
    assert!(play.held().current_directory().is_some());

    // Two notices heard before a read began: that read covers both.
    play.notice();
    play.notice();
    play.step(true);
    play.step(true);
    assert_eq!(play.reads(), 3);

    // A notice heard before a read began but delivered after it: the read
    // reads what it says.
    play.notice();
    play.notice();
    let mut heard = play.hold_answers().into_iter();
    play.queue(heard.next().unwrap());
    play.step(true);
    assert_eq!(play.reads(), 4);
    play.queue(heard.next().unwrap());
    play.step(true);
    play.step(true);
    assert_eq!(play.reads(), 4);
    assert!(play.held().current_directory().is_some());
}

#[test]
fn notices_while_a_read_is_out_leave_one_read_after_it() {
    let mut play = Play::new();
    play.step(true);
    let opening = play.hold_answers();
    play.notice();
    play.notice();
    play.notice();
    play.step(true);
    assert_eq!(play.reads(), 1, "one read out at a time");
    for event in opening {
        play.queue(event);
    }
    play.step(true);
    assert_eq!(play.reads(), 2, "then one read for every notice since");
    play.step(true);
    play.step(true);
    assert_eq!(play.reads(), 2);
    assert!(play.held().current_directory().is_some());
}

#[test]
fn a_pause_marks_the_directory_stale_retires_the_read_out_and_waits_for_a_notice() {
    let mut play = Play::new();
    play.step(true);
    play.step(true);
    play.notice();
    play.step(true);
    assert!(play.held().current_directory().is_some());

    // The watch pauses before opening again: what it would have said in the
    // gap is unknown.
    play.pause();
    assert!(play.step(true), "the directory shows as out of date");
    assert!(play.held().current_directory().is_none());
    assert_eq!(play.held().this_computer(), Some(HERE));
    for _ in 0..5 {
        play.step(true);
    }
    assert_eq!(play.reads(), 1, "no read until the reopened watch says");
    // The reopened watch's first notice reads once.
    play.notice();
    play.step(true);
    assert_eq!(play.reads(), 2);
    play.step(true);
    assert!(play.held().current_directory().is_some());

    // A read out when the watch pauses: its answer, arriving after the
    // pause, can't make the directory current again.
    play.notice();
    play.step(true);
    assert_eq!(play.reads(), 3);
    let before_the_pause = play.hold_answers();
    play.pause();
    play.step(true);
    for event in before_the_pause {
        play.queue(event);
    }
    assert!(!play.step(true));
    assert!(play.held().current_directory().is_none());
    for _ in 0..5 {
        play.step(true);
    }
    assert_eq!(play.reads(), 3);
    play.notice();
    play.step(true);
    play.step(true);
    assert_eq!(play.reads(), 4);
    assert!(play.held().current_directory().is_some());
}

#[test]
fn a_pause_before_the_first_notice_still_reads_at_the_reopened_watchs_first() {
    let mut play = Play::new();
    play.step(true);
    let opening = play.hold_answers();
    play.pause();
    play.step(true);
    for event in opening {
        play.queue(event);
    }
    play.step(true);
    assert_eq!(play.held().this_computer(), None, "the retired answer");
    play.notice();
    play.step(true);
    assert_eq!(play.reads(), 2);
    play.step(true);
    assert_eq!(play.held().this_computer(), Some(HERE));
}

#[test]
fn going_out_of_sight_drops_the_watch_and_coming_back_reads_afresh() {
    let mut play = Play::new();
    play.step(true);
    play.step(true);
    let generation = play.held().directory.generation;
    play.step(false);
    assert!(play.held().current_directory().is_none());
    assert_eq!(
        play.held().this_computer(),
        Some(HERE),
        "this computer is still the one read over this connection"
    );
    // The dropped watch's notices, and frames out of sight, read nothing.
    play.queue(Event::Notice(generation, 2));
    for _ in 0..5 {
        play.step(false);
    }
    assert_eq!(play.reads(), 1);
    play.step(true);
    assert_eq!(play.reads(), 2);
    play.step(true);
    assert!(play.held().current_directory().is_some());
}

#[test]
fn one_reconnect_between_frames_retires_both_directory_and_permission_reads() {
    use crate::source::connection::connection_changed;
    use alfonso_core::wire::permissions;
    use subc_client_rs::ConnectionState;

    let mut play = Play::new();
    let reply: Value = serde_json::from_str(include_str!(
        "../../../fixtures/permissions-fleet-v1.6/served-list-applied.json"
    ))
    .unwrap();
    play.step(true);
    let old = play.hold_answers();
    assert_eq!(old.len(), 1);
    let data = &mut play.app.data;
    data.force_permission_read(true);
    let (old_list, _) = data.begin_permission_read(true).unwrap();

    // Both events can arrive before Projects gets a frame. Permissions
    // learns of them from the connection, Projects from the new epoch.
    connection_changed(data, ConnectionState::Dropped);
    assert!(data.begin_permission_read(true).is_none());
    connection_changed(data, ConnectionState::Restored { epoch: 2 });
    let (fresh_list, call) = data.begin_permission_read(true).unwrap();
    assert!(call.since.is_none());
    data.permission_read_landed(old_list, permissions::inventory(&reply["reply"]));
    assert!(data.permissions.failed.is_some(), "late list was accepted");
    play.answer(Next::Reply(old_member()));
    play.step(true);
    assert_eq!(play.reads(), 2);
    for late in old {
        play.queue(late);
    }
    play.step(true);
    let directory = play.held().current_directory().unwrap();
    assert!(directory.projects.is_empty(), "late directory was accepted");
    assert_eq!(play.held().this_computer(), Some(HERE));
    let data = &mut play.app.data;
    data.permission_read_landed(fresh_list, permissions::inventory(&reply["reply"]));
    assert!(data.permissions.failed.is_none());
    let list = data.permissions.inventory.as_ref().unwrap();
    assert!(!list.grants.is_empty());
    assert_eq!(list.version, reply["reply"]["version"]);
    assert!(data.begin_permission_read(false).is_none());
    play.step(true);
    assert_eq!(play.reads(), 2);
}

#[test]
fn a_new_connection_forgets_this_computer_and_ignores_the_old_ones_answers() {
    let mut play = Play::new();
    play.step(true);
    play.step(true);
    play.notice();
    play.notice();
    play.step(true);
    let old = play.hold_answers();
    play.app.data.sign_ins_transport_epoch = Some(0);
    play.step(true);
    assert_eq!(play.held().this_computer(), None);
    assert!(play.held().directory().is_none());
    play.app.data.sign_ins_transport_epoch = Some(2);
    play.answer(Next::Reply(old_member()));
    let old_generation = play.held().directory.generation;
    play.step(true);
    assert_eq!(play.reads(), 3);
    for event in old {
        play.queue(event);
    }
    play.queue(Event::Notice(old_generation, 9));
    play.step(true);
    play.step(true);
    assert_eq!(play.reads(), 3);
    let directory = play.held().current_directory().unwrap();
    assert!(directory.projects.is_empty(), "the new connection's reply");
}

#[test]
fn this_computer_stays_through_failed_reads_until_a_reply_says_otherwise() {
    let mut play = Play::new();
    play.step(true);
    play.step(true);
    play.answer(Next::Refusal("busy"));
    play.notice();
    play.step(true);
    play.notice();
    play.step(true);
    assert_eq!(play.reads(), 2);
    assert_eq!(play.held().this_computer(), Some(HERE));
    assert!(play.held().current_directory().is_none());
    assert!(play.held().directory().is_some(), "the last reply stays");
    for _ in 0..5 {
        play.step(true);
    }
    assert_eq!(
        play.reads(),
        2,
        "a failed read is not tried again by itself"
    );

    // A reply from before `thisComputer` names no computer here.
    play.answer(Next::Reply(before_this_computer()));
    play.notice();
    play.step(true);
    play.step(true);
    assert_eq!(play.held().this_computer(), None);
    assert!(play.held().current_directory().is_some());

    // Nor does a directory this computer doesn't offer.
    play.answer(Next::Reply(fleet()));
    play.notice();
    play.step(true);
    play.step(true);
    assert_eq!(play.held().this_computer(), Some(HERE));
    play.answer(Next::Refusal("unknown_op"));
    play.notice();
    play.step(true);
    play.step(true);
    assert_eq!(play.held().this_computer(), None);
    assert!(play.held().directory().is_none());
}
