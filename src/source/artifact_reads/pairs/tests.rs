//! The place's pair of watches through its whole life, with stand-in
//! subscriptions whose opening and dropping the tests see, on a runtime
//! the tests turn by hand.

use std::sync::Mutex;
use std::sync::atomic::AtomicUsize;

use alfonso_core::wire::artifacts::{Artifacts, Fetch, ListAction, Page, Scope};
use alfonso_core::wire::{Op, SnapshotEvent};
use tokio::sync::oneshot;

use super::*;

/// The stand-in subscriptions: what opened and closed, in order, how many
/// are open, and the most that ever were at once.
#[derive(Default)]
struct Subscriptions {
    log: Mutex<Vec<String>>,
    open: AtomicUsize,
    most: AtomicUsize,
}

/// One open stand-in subscription, closed when dropped, as a real one is
/// when its watch's future is.
struct Subscribed(Arc<Subscriptions>, String);

impl Drop for Subscribed {
    fn drop(&mut self) {
        self.0.open.fetch_sub(1, Ordering::SeqCst);
        self.0.note(format!("closed {}", self.1));
    }
}

impl Subscriptions {
    fn note(&self, line: String) {
        self.log.lock().unwrap().push(line);
    }

    fn log(&self) -> Vec<String> {
        self.log.lock().unwrap().clone()
    }

    fn open(&self) -> usize {
        self.open.load(Ordering::SeqCst)
    }

    /// A pair's body that subscribes, a turn of the runtime after it
    /// starts as a real subscription waits on the module, and then holds
    /// it until `ends` says it ended by itself, or forever.
    fn body(self: &Arc<Self>, name: String, ends: Option<oneshot::Receiver<()>>) -> Body {
        let subscriptions = self.clone();
        Box::pin(async move {
            tokio::task::yield_now().await;
            let open = subscriptions.open.fetch_add(1, Ordering::SeqCst) + 1;
            subscriptions.most.fetch_max(open, Ordering::SeqCst);
            subscriptions.note(format!("opened {name}"));
            let _held = Subscribed(subscriptions.clone(), name);
            match ends {
                Some(ends) => {
                    let _ = ends.await;
                }
                None => std::future::pending::<()>().await,
            }
        })
    }

    fn stopped(self: &Arc<Self>, name: String) -> Stopped {
        let subscriptions = self.clone();
        Box::new(move || subscriptions.note(format!("stopped {name}")))
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// Lets every task the runtime holds run until it waits.
fn turn(runtime: &tokio::runtime::Runtime) {
    runtime.block_on(async {
        for _ in 0..16 {
            tokio::task::yield_now().await;
        }
    });
}

fn name(watch: &PlaceWatch, opening: &Opening) -> String {
    match watch {
        PlaceWatch::List(key) => format!("{key} {}", opening.number),
        PlaceWatch::Changes => format!("changes {}", opening.number),
    }
}

/// Opens or renews `watch` with stand-ins that hold their subscriptions.
fn follow(
    pairs: &mut Pairs,
    runtime: &tokio::runtime::Runtime,
    subs: &Arc<Subscriptions>,
    watch: PlaceWatch,
) {
    pairs.follow(runtime.handle(), watch, |watch, opening| {
        let name = name(watch, opening);
        (subs.body(name.clone(), None), subs.stopped(name))
    });
}

fn list(key: &str) -> PlaceWatch {
    PlaceWatch::List(key.into())
}

/// From one list to several and back, each change once the runtime has
/// turned: the pair held closes, and says it stopped, before the next
/// subscribes. Changes made faster than the runtime turns open none of the
/// pairs passed by, and never two at once. The pair still wanted is renewed,
/// not opened again; one whose watches ended by themselves is opened again;
/// with nothing in sight, and when the window goes, none is held.
#[test]
fn the_place_never_holds_two_pairs_however_fast_what_is_in_sight_changes() {
    let runtime = runtime();
    let subs = Arc::new(Subscriptions::default());
    let mut pairs = Pairs::default();
    follow(&mut pairs, &runtime, &subs, list("a"));
    turn(&runtime);
    assert_eq!(subs.log(), ["opened a 1"]);
    assert_eq!(pairs.current().load(Ordering::SeqCst), 1);

    follow(&mut pairs, &runtime, &subs, PlaceWatch::Changes);
    assert_eq!(pairs.current().load(Ordering::SeqCst), 2);
    turn(&runtime);
    assert_eq!(
        subs.log()[1..],
        ["closed a 1", "stopped a 1", "opened changes 2"]
    );
    assert_eq!(subs.open(), 1);

    // The pair still wanted is renewed, however many polls want it.
    for _ in 0..3 {
        follow(&mut pairs, &runtime, &subs, PlaceWatch::Changes);
        turn(&runtime);
    }
    assert_eq!(subs.log().len(), 4, "{:?}", subs.log());

    // Faster than the runtime turns: b, then several again, then c.
    follow(&mut pairs, &runtime, &subs, list("b"));
    follow(&mut pairs, &runtime, &subs, PlaceWatch::Changes);
    follow(&mut pairs, &runtime, &subs, list("c"));
    turn(&runtime);
    assert_eq!(
        subs.log()[4..],
        [
            "closed changes 2",
            "stopped changes 2",
            "stopped b 3",
            "stopped changes 4",
            "opened c 5",
        ]
    );
    assert_eq!(subs.open(), 1);
    assert_eq!(subs.most.load(Ordering::SeqCst), 1, "two pairs at once");

    // Nothing in sight: c closes and none opens.
    pairs.close();
    assert_eq!(pairs.current().load(Ordering::SeqCst), 0);
    turn(&runtime);
    assert_eq!(subs.open(), 0);
    assert_eq!(subs.log()[9..], ["closed c 5", "stopped c 5"]);

    // A pair whose watches end by themselves, as when the window stopped
    // renewing them, is opened again when next wanted.
    let (end, ends) = oneshot::channel();
    let mut ends = Some(ends);
    pairs.follow(runtime.handle(), list("d"), |watch, opening| {
        let name = name(watch, opening);
        (subs.body(name.clone(), ends.take()), subs.stopped(name))
    });
    turn(&runtime);
    end.send(()).unwrap();
    turn(&runtime);
    assert_eq!(subs.open(), 0);
    follow(&mut pairs, &runtime, &subs, list("d"));
    turn(&runtime);
    assert_eq!(
        subs.log()[11..],
        ["opened d 6", "closed d 6", "opened d 7"],
        "ended by itself, it needs no stopping"
    );

    // The window goes, and with it what holds the pairs.
    drop(pairs);
    turn(&runtime);
    assert_eq!(subs.open(), 0);
    assert_eq!(subs.log()[14..], ["closed d 7", "stopped d 7"]);
    assert_eq!(subs.most.load(Ordering::SeqCst), 1);
}

/// The one list's own pair: its first snapshot is the list's first page,
/// which counts as watched, so no timed read is due. Once the pair closes,
/// the read a hint asked for stops, the list is told its watches stopped,
/// after what they sent, and the timed read takes over again; the hint
/// read's answer, landing late, is dropped.
#[test]
fn a_closed_lists_pair_hands_the_list_back_to_its_timed_reads() {
    let runtime = runtime();
    let key = Scope {
        project: Some("p".into()),
        ..Scope::default()
    }
    .key();
    let op = Op::CoreArtifactListForUserWatch;
    let mut lists = Artifacts::default();
    let mut queue = lists.receiver(&key).expect("one queue");
    let sender = lists.by_agent[&key].watches[0].sender();
    let hint_reads = super::super::HintReads::default();
    let mut pairs = Pairs::default();
    pairs.follow(runtime.handle(), PlaceWatch::List(key.clone()), |_, _| {
        let shows = sender.clone();
        let body: Body = Box::pin(async move {
            for op in [op, Op::CoreReviewListForUserWatch] {
                let snapshot =
                    SnapshotEvent::Versioned(op, Page::default(), Vec::new(), "d".into());
                let _ = shows.send(snapshot);
            }
            let _ = shows.send(SnapshotEvent::Hint(op, "changed".into()));
            std::future::pending::<()>().await;
        });
        let stopped = super::super::list_stopped(sender.clone(), hint_reads.clone());
        (body, stopped)
    });
    turn(&runtime);
    // Applies what waits in the queue; says whether a hint asked for a read.
    let take = |lists: &mut Artifacts, queue: &mut tokio::sync::mpsc::UnboundedReceiver<_>| {
        let mut asked = false;
        while let Ok(event) = queue.try_recv() {
            asked |= matches!(
                lists.apply_event(&key, event, &[]).0,
                Some(ListAction::Hint(..))
            );
        }
        asked
    };
    assert!(take(&mut lists, &mut queue), "the hint asks for a read");
    let read = runtime.spawn(std::future::pending::<()>());
    hint_reads.lock().unwrap().push(read.abort_handle());
    assert!(
        lists.by_agent[&key].read,
        "the snapshots are its first page"
    );
    assert_eq!(lists.read_request(&key), None, "a watched list is not read");

    pairs.close();
    turn(&runtime);
    assert!(read.is_finished(), "the hint read outlived its pair");
    take(&mut lists, &mut queue);
    let late = SnapshotEvent::HintRead(op, "changed".into(), Ok((Page::default(), Vec::new())));
    sender.send(late).unwrap();
    take(&mut lists, &mut queue);
    assert!(
        !lists.by_agent[&key].watches[0].has_digest("changed"),
        "the late hint read was taken"
    );
    assert!(
        lists.by_agent[&key]
            .watches
            .iter()
            .all(|watch| !watch.live())
    );
    assert_eq!(lists.read_request(&key), Some(Fetch::Fresh(1)));
}

/// A pair subscribes only once the task of the pair before it has
/// finished, however long that one takes to let go of its subscriptions.
#[test]
fn a_pair_subscribes_only_once_the_pair_before_it_has_finished() {
    let runtime = runtime();
    let subs = Arc::new(Subscriptions::default());
    let mut pairs = Pairs::default();
    let (finish, finishing) = oneshot::channel::<()>();
    // The pair closed before, still finishing.
    pairs.closing = Some(runtime.spawn(async move {
        let _ = finishing.await;
    }));
    follow(&mut pairs, &runtime, &subs, list("a"));
    turn(&runtime);
    assert_eq!(subs.open(), 0, "opened while the pair before still ran");
    finish.send(()).unwrap();
    turn(&runtime);
    assert_eq!(subs.log(), ["opened a 1"]);
}
