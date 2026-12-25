//! Every request each link carried, in worlds alike in every way but what
//! the Sessions list is asked for: nothing (the window stays on its
//! Fonsos), the list itself, or one computer's persona choices. The worlds
//! run side by side, frame for frame, so the readers the app already has
//! ask the same in each, and only the difference is put down to Sessions:
//! a directory read, then one watch and one list per computer, or one
//! persona read. Nothing a reader asked with the list closed goes unasked
//! with it open, and no difference is a transcript, an approval or a write.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, Instant};

use alfonso_core::panes::quick_sessions::ScopeStatus;
use alfonso_core::wire::{Link, Op};

use super::*;
use crate::source::quick_sessions::recorders::Received;

/// What the Sessions list is asked for in one world.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Asks {
    /// Nothing: the window stays on its Fonsos.
    Nothing,
    /// The window shows the Sessions list.
    List,
    /// The window stays on its Fonsos and a test asks for computer A's
    /// persona choices, as a first-message editor would.
    Personas,
}

/// The app, connected, with this computer's stand-in daemon and paired
/// computers A and B, every one of which records all it is asked.
struct World {
    asks: Asks,
    rig: Rig,
    a: Arc<Ledger>,
    b: Arc<Ledger>,
}

impl World {
    fn new(asks: Asks) -> Self {
        let mut rig = Rig::with_service_sized((1280., 800.));
        // The app's own connection answers, as the connection driver says
        // so, so every reader that waits for it starts.
        let live = rig.rt.state.live.as_ref().unwrap();
        live.queue_for_test(|data| {
            data.apply_link_answer(Link::Connected {
                modules: 4,
                ready: 4,
            });
        });
        let here = session(&rig, (HERE, "Here"), "h1", Some("Here"), "/w/here", 2);
        rig.service().script.set_rows(vec![here]);
        let a = ledger_computer(&[session(&rig, (A, "Studio"), "a1", Some("On A"), "/w/a", 1)]);
        let b = ledger_computer(&[session(
            &rig,
            (B, "Workshop"),
            "b1",
            Some("On B"),
            "/w/b",
            3,
        )]);
        pair_ledgers(
            &mut rig,
            &[("fa", Some(A), Some(&a)), ("fb", Some(B), Some(&b))],
        );
        // Every world's window offers Sessions and has its switch pressed
        // once; only the list's world presses Sessions.
        offer(&mut rig);
        match asks {
            Asks::List => press_switch(&mut rig, SESSIONS),
            Asks::Nothing | Asks::Personas => press_switch(&mut rig, FONSOS),
        }
        if asks == Asks::Personas {
            rig.want_personas(&[A], &[]);
        }
        Self { asks, rig, a, b }
    }

    /// Whether what this world asks for has been read.
    fn ready(&self) -> bool {
        match self.asks {
            Asks::Nothing => true,
            Asks::List => [HERE, A, B]
                .iter()
                .all(|id| self.rig.status(1, id) == Some(ScopeStatus::Complete)),
            Asks::Personas => self.a.answered("session.personas") == 1,
        }
    }

    /// Everything this computer's daemon was asked, as its operation with
    /// `subscription` after it for one that opened a subscription.
    fn here(&self) -> Vec<String> {
        self.rig
            .service()
            .received()
            .into_iter()
            .map(
                |Received {
                     op, subscription, ..
                 }| {
                    if subscription {
                        format!("{op} subscription")
                    } else {
                        op
                    }
                },
            )
            .collect()
    }
}

/// Polls every world in turn, frame for frame, until each is `ready`, and
/// as long again as `extra` frames after that.
fn side_by_side<T, R>(
    worlds: &mut [T],
    frame: impl Fn(&mut T) -> R,
    ready: impl Fn(&T) -> bool,
    extra: usize,
) {
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut left = extra;
    loop {
        for world in worlds.iter_mut() {
            frame(world);
        }
        std::thread::sleep(Duration::from_millis(3));
        if worlds.iter().all(&ready) {
            if left == 0 {
                return;
            }
            left -= 1;
        } else {
            assert!(Instant::now() < deadline, "the worlds never settled");
        }
    }
}

/// How many times each line appears.
fn tally(lines: &[String]) -> BTreeMap<String, usize> {
    let mut tally = BTreeMap::new();
    for line in lines {
        *tally.entry(line.clone()).or_default() += 1;
    }
    tally
}

/// What `open` asked more often than `base`, by how many times; and what
/// `base` asked that `open` never did.
fn difference(base: &[String], open: &[String]) -> (BTreeMap<String, usize>, BTreeSet<String>) {
    let (base, open) = (tally(base), tally(open));
    let added = open
        .iter()
        .filter_map(|(line, count)| {
            let before = base.get(line).copied().unwrap_or(0);
            (*count > before).then(|| (line.clone(), count - before))
        })
        .collect();
    let missing = base
        .keys()
        .filter(|line| !open.contains_key(*line))
        .cloned()
        .collect();
    (added, missing)
}

/// Lines and counts, written out for the report.
fn show(lines: &BTreeMap<String, usize>) -> String {
    lines
        .iter()
        .map(|(line, count)| format!("{line} \u{d7}{count}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The directory's own requests: its read and its watch.
fn directory() -> [String; 2] {
    [
        Op::ProjectComputers.name().to_owned(),
        format!("{} subscription", Op::ProjectComputersWatch.name()),
    ]
}

/// Whether `line` is one of the Sessions list's own requests.
fn sessions(line: &str) -> bool {
    line.starts_with("session.watch")
        || line.starts_with("session.list")
        || line.starts_with("session.personas")
}

#[test]
fn the_sessions_list_adds_only_its_own_reads_to_every_link() {
    let mut worlds = [
        World::new(Asks::Nothing),
        World::new(Asks::List),
        World::new(Asks::Personas),
    ];
    side_by_side(
        &mut worlds,
        |world| world.rig.rt.frame(1. / 60.),
        World::ready,
        60,
    );
    let [nothing, list, personas] = &worlds;

    // With nothing asked, no link carries a request of the list's, and the
    // directory is not read for it.
    for (link, lines) in [
        ("this computer", nothing.here()),
        ("A", asked(&nothing.a)),
        ("B", asked(&nothing.b)),
    ] {
        println!("nothing asked, {link}: {}", show(&tally(&lines)));
        assert!(
            !lines.iter().any(|line| sessions(line)),
            "{link}: {lines:?}"
        );
    }
    assert_eq!(nothing.rig.service().directory_reads(), 0);
    assert!(
        !nothing.here().iter().any(|line| directory().contains(line)),
        "no directory interest"
    );

    // Each world against the one that asks for nothing, link by link: what
    // it adds, and that it leaves out nothing another reader asked.
    let watch_and_list = || {
        BTreeMap::from([
            ("session.list".to_owned(), 1),
            ("session.watch watch".to_owned(), 1),
        ])
    };
    let cases = [
        (
            "the list",
            list,
            BTreeMap::from([
                ("session.list".to_owned(), 1),
                ("session.watch subscription".to_owned(), 1),
            ]),
            watch_and_list(),
            watch_and_list(),
        ),
        (
            "A's personas",
            personas,
            BTreeMap::new(),
            BTreeMap::from([("session.personas".to_owned(), 1)]),
            BTreeMap::new(),
        ),
    ];
    for (asks, world, here_adds, a_adds, b_adds) in cases {
        for (link, base, lines, expected) in [
            ("this computer", nothing.here(), world.here(), here_adds),
            ("A", asked(&nothing.a), asked(&world.a), a_adds),
            ("B", asked(&nothing.b), asked(&world.b), b_adds),
        ] {
            let (mut added, missing) = difference(&base, &lines);
            println!("{asks}, {link}: adds {}", show(&added));
            assert!(
                missing.is_empty(),
                "{asks}, {link}: never asked {missing:?}"
            );
            // The directory is read for the list or the persona choices,
            // over this computer's link only.
            for line in directory() {
                if link == "this computer" {
                    assert!(added.remove(&line).is_some(), "{asks}: {line}");
                }
            }
            assert_eq!(added, expected, "{asks}, {link}");
        }
    }
    assert!(list.rig.service().directory_reads() >= 1);
    assert!(personas.rig.service().directory_reads() >= 1);
}

/// A connected window whose focused Fonso lives on the paired Workshop,
/// read over Workshop's link by the readers the app already has, with the
/// Shed paired too, and this computer's reads going to a recorder that is
/// not this computer's own connection; showing the Sessions list if
/// `list`.
struct PairedWorld {
    list: bool,
    connected: Connected,
}

impl PairedWorld {
    fn new(list: bool) -> Self {
        let mut connected = Connected::new(true, true);
        click_key(
            &mut connected.window.rt,
            if list { SESSIONS } else { FONSOS },
        );
        Self { list, connected }
    }

    fn ready(&self) -> bool {
        let window = &self.connected.window;
        paired_reads::read_from_paired(&window.rt, &window.agent)
            && (!self.list || self.connected.read(1))
    }
}

#[test]
fn readers_of_a_fonso_on_a_paired_computer_ask_the_same_with_the_list_open() {
    let mut worlds = [PairedWorld::new(false), PairedWorld::new(true)];
    side_by_side(
        &mut worlds,
        |world| world.connected.window.rt.frame(0.),
        PairedWorld::ready,
        60,
    );
    let [closed, open] = [&worlds[0].connected, &worlds[1].connected];
    assert_eq!(closed.directory_reads(), 0);
    assert!(open.directory_reads() >= 1);
    let base = asked(&closed.workshop);
    assert!(
        base.iter()
            .any(|line| line.starts_with("session.transcript")),
        "the Fonso's chat is read on Workshop: {base:?}"
    );
    for (link, base, lines, expected) in [
        (
            "this computer",
            asked(&closed.window.here),
            asked(&open.window.here),
            BTreeMap::new(),
        ),
        (
            "Workshop",
            base,
            asked(&open.workshop),
            BTreeMap::from([
                ("session.list".to_owned(), 1),
                ("session.watch watch".to_owned(), 1),
            ]),
        ),
        (
            "Shed",
            asked(&closed.shed),
            asked(&open.shed),
            BTreeMap::from([
                ("session.list".to_owned(), 1),
                ("session.watch watch".to_owned(), 1),
            ]),
        ),
    ] {
        let (added, missing) = difference(&base, &lines);
        println!(
            "{link}: closed {}; the list adds {}",
            show(&tally(&base)),
            show(&added)
        );
        assert!(missing.is_empty(), "{link}: never asked {missing:?}");
        assert_eq!(added, expected, "{link}");
    }
    // This computer is listed, but its reads here go over a stand-in that
    // is not its own connection, so nothing is read for it.
    let rail = open.rail(1).unwrap();
    let here = &rail.owners[&crate::source::quick_sessions::tests::key(HERE)];
    assert!(!here.bound);
}

/// Once the list closes, nothing is read for it again: not when the
/// pairings are handed over again, the clock moves or a window opens.
#[test]
fn a_closed_list_reads_nothing_more() {
    let mut worlds = [World::new(Asks::List)];
    side_by_side(
        &mut worlds,
        |world| world.rig.rt.frame(1. / 60.),
        World::ready,
        20,
    );
    let [list] = &mut worlds;
    press_switch(&mut list.rig, FONSOS);
    list.rig
        .until("the list let go", |rig| rig.consumers() == 0);
    list.rig.settle();
    // The list's own requests on every link, and the directory reads.
    let read = |world: &World| {
        let mut lines = world.here();
        lines.extend(asked(&world.a).into_iter().map(|line| format!("A {line}")));
        lines.extend(asked(&world.b).into_iter().map(|line| format!("B {line}")));
        lines.retain(|line| {
            sessions(line.trim_start_matches("A ").trim_start_matches("B "))
                || directory().contains(line)
        });
        (lines, world.rig.service().directory_reads())
    };
    let closed = read(list);
    let (a, b) = (list.a.clone(), list.b.clone());
    let rig = &mut list.rig;
    pair_ledgers(rig, &[("fa", Some(A), Some(&a)), ("fb", Some(B), Some(&b))]);
    rig.rt.update(|s, _| {
        s.model.now += 60_000;
        s.open_test_window("w2");
        let id = s.windows.id(Some("w2")).unwrap();
        s.windows.get_mut(id).on_screen = true;
    });
    rig.settle();
    assert_eq!(read(list), closed);
    assert_eq!(list.rig.consumers(), 0);
}
