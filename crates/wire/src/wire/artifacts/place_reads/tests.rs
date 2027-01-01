//! One computer's reads of the Artifacts place's lists as the app drives
//! them: windows bring lists into sight and take them out, reads begin and
//! answer, the person asks for next pages, and watches say what changed.

use std::collections::HashSet;
use std::time::Instant;

use super::*;
use crate::wire::Op;
use crate::wire::artifacts::{REREAD, Scope};

/// The key of project `id`'s list.
fn project(id: &str) -> String {
    Scope {
        project: Some(id.into()),
        ..Scope::default()
    }
    .key()
}

fn projects(ids: &[&str]) -> HashSet<String> {
    ids.iter().map(|id| project(id)).collect()
}

/// What a read answers: no rows, the list going on after `next` when given.
fn page(next: Option<&str>) -> Page {
    Page {
        next: (next.map(str::to_owned), None),
        ..Page::default()
    }
}

/// One computer as the app drives it: its lists, the pair of watches it
/// holds for the place, and the most reads it ever had under way.
#[derive(Default)]
struct Computer {
    lists: Artifacts,
    held: Option<PlaceWatch>,
    /// Pairs opened and not yet let go.
    pairs: usize,
    most: usize,
}

impl Computer {
    /// Every window together now shows `shown`. Returns the reads let go.
    fn show(&mut self, shown: &HashSet<String>) -> Vec<u64> {
        let gone = self.lists.place_demand(shown);
        let wanted = place_watch(shown);
        if wanted != self.held {
            // The pair held before is let go before another opens.
            if self.held.take().is_some() {
                self.pairs -= 1;
            }
            if wanted.is_some() {
                self.pairs += 1;
            }
            self.held = wanted;
        }
        assert!(self.pairs <= 1, "one pair of watches at most");
        gone
    }

    fn poll(&mut self) -> Vec<Start> {
        let starts = self.lists.place_starts();
        let under_way = self.lists.place_reads();
        assert!(under_way <= MAX_READS, "{under_way} reads under way");
        self.most = self.most.max(under_way);
        starts
    }

    /// Read `start` answers with `next`, as the app takes it: only while
    /// it is still the list's read.
    fn answer(&mut self, start: &Start, next: Option<&str>) -> bool {
        if !self.lists.place_finish(&start.key, start.ticket) {
            return false;
        }
        let fresh = matches!(start.fetch, Fetch::Fresh(_));
        self.lists
            .apply_page(&start.key, fresh, Ok(page(next)), &[]);
        true
    }
}

fn keys_of(starts: &[Start]) -> Vec<(String, Fetch)> {
    starts
        .iter()
        .map(|start| (start.key.clone(), start.fetch.clone()))
        .collect()
}

fn hint(op: Op, digest: &str) -> SnapshotEvent<Page> {
    SnapshotEvent::Hint(op, digest.into())
}

/// Six lists in two windows, on this computer and a paired one: from one
/// list to a union of six, with next pages asked during first reads and
/// watches saying again and again that something changed, then back to one
/// list and to none. Each computer reads at most four at once, holds one
/// pair of watches at most (the list's own, or one of the unrestricted
/// list for the union), and drops what answers after its list left sight.
#[test]
fn six_lists_read_four_at_a_time_on_each_computer_from_one_list_to_a_union_and_back() {
    let mut computers = [Computer::default(), Computer::default()];
    for computer in &mut computers {
        // One window shows project p1 alone: its own pair of watches.
        assert!(computer.show(&projects(&["p1"])).is_empty());
        assert_eq!(computer.held, Some(PlaceWatch::List(project("p1"))));
        let first = computer.poll();
        assert_eq!(keys_of(&first), [(project("p1"), Fetch::Fresh(1))]);
        assert!(computer.answer(&first[0], Some("p1-page-2")));
        assert!(computer.poll().is_empty(), "read once until due");

        // Window one shows p1 to p4 and window two p3 to p6: six lists,
        // the two windows' p3 and p4 read once. The list's own pair goes
        // and one pair of the unrestricted list stands for all six.
        let union: HashSet<String> = projects(&["p1", "p2", "p3", "p4"])
            .union(&projects(&["p3", "p4", "p5", "p6"]))
            .cloned()
            .collect();
        assert_eq!(union.len(), 6);
        assert!(computer.show(&union).is_empty());
        assert_eq!(computer.held, Some(PlaceWatch::Changes));
        // Show more on p1 while nothing else of it is read: its next page
        // goes first, then the lists never read, in the order of keys.
        computer.lists.place_more(&[project("p1")]);
        let mut under_way = computer.poll();
        assert_eq!(
            keys_of(&under_way),
            [
                (project("p1"), Fetch::Next(Some("p1-page-2".into()), None)),
                (project("p2"), Fetch::Fresh(1)),
                (project("p3"), Fetch::Fresh(1)),
                (project("p4"), Fetch::Fresh(1)),
            ]
        );
        assert!(computer.poll().is_empty(), "p5 and p6 wait their turn");
        // The unrestricted list changes again and again while four read:
        // its first snapshot says nothing, each new digest makes every list
        // in sight due again, and none of that begins a fifth read.
        let mut changes = Changes::default();
        for (event, changed) in [
            (hint(Op::CoreArtifactListForUserWatch, "a1"), false),
            (hint(Op::CoreReviewListForUserWatch, "r1"), false),
            (hint(Op::CoreArtifactListForUserWatch, "a1"), false),
            (hint(Op::CoreArtifactListForUserWatch, "a2"), true),
            (hint(Op::CoreReviewListForUserWatch, "r2"), true),
        ] {
            assert_eq!(changes.changed(&event), changed);
            if changed {
                computer.lists.read_again_of(&union);
            }
            assert!(computer.poll().is_empty());
        }
        // Asking for more of p1 again while its next page is read asks for
        // nothing more: one next page at a time.
        computer.lists.place_more(&[project("p1")]);
        assert!(computer.poll().is_empty());
        let mut reads: Vec<(String, Fetch)> = keys_of(&under_way);
        // Answer one read at a time, the oldest first, until nothing is due.
        while !under_way.is_empty() {
            let start = under_way.remove(0);
            assert!(computer.answer(&start, None));
            let more = computer.poll();
            reads.extend(keys_of(&more));
            under_way.extend(more);
        }
        assert_eq!(computer.most, MAX_READS);
        // p5 and p6 began only as earlier reads answered, before the lists
        // that changed under their reads were read again. p1 was read again
        // with both its pages.
        assert_eq!(
            reads[4..],
            [
                (project("p5"), Fetch::Fresh(1)),
                (project("p6"), Fetch::Fresh(1)),
                (project("p1"), Fetch::Fresh(2)),
                (project("p2"), Fetch::Fresh(1)),
                (project("p3"), Fetch::Fresh(1)),
                (project("p4"), Fetch::Fresh(1)),
            ]
        );
        for (id, expected) in [
            ("p1", 1),
            ("p2", 2),
            ("p3", 2),
            ("p4", 2),
            ("p5", 1),
            ("p6", 1),
        ] {
            let first_pages = reads
                .iter()
                .filter(|(key, fetch)| *key == project(id) && matches!(fetch, Fetch::Fresh(_)))
                .count();
            // Since the union came into sight: p2 to p4 were read then, and
            // once more for the changes that came while they were read; p1
            // only once more, as it was read alone before; p5 and p6 began
            // after those changes.
            assert_eq!(first_pages, expected, "{id}");
        }
        // No change the unrestricted list shows makes a list count as
        // watched: each stays due on the timer.
        assert!(
            computer
                .lists
                .by_agent
                .values()
                .all(|listing| listing.watches.iter().all(|watch| !watch.live()))
        );

        // Four reads under way again, then the windows show p6 alone: the
        // three other reads are let go and their answers dropped; p6 takes
        // its own pair of watches back.
        computer.lists.read_again_of(&union);
        let late = computer.poll();
        assert_eq!(late.len(), MAX_READS);
        let gone = computer.show(&projects(&["p6"]));
        assert_eq!(computer.held, Some(PlaceWatch::List(project("p6"))));
        assert_eq!(gone.len(), MAX_READS);
        assert_eq!(computer.lists.place_reads(), 0);
        for start in &late {
            assert!(!computer.answer(start, Some("late")), "{}", start.key);
        }
        let p6 = computer.poll();
        assert_eq!(keys_of(&p6), [(project("p6"), Fetch::Fresh(1))]);

        // Every window closes: nothing is read or watched.
        assert_eq!(computer.show(&HashSet::new()), [p6[0].ticket]);
        assert_eq!(computer.held, None);
        assert_eq!(computer.pairs, 0);
        assert!(!computer.answer(&p6[0], None));
        assert!(computer.poll().is_empty());
        assert_eq!(computer.lists.place_reads(), 0);
    }
    // Each computer's reads are counted on their own.
    assert!(computers.iter().all(|computer| computer.most == MAX_READS));
}

/// The unrestricted list's first page may not show a change further down a
/// narrower list. With no new digest, the lists of a union are still read
/// again once [`REREAD`] has passed since their last read.
#[test]
fn a_change_outside_the_unrestricted_first_page_is_read_when_the_lists_are_due() {
    let mut computer = Computer::default();
    let union = projects(&["older", "newer"]);
    computer.show(&union);
    let starts = computer.poll();
    assert_eq!(starts.len(), 2);
    for start in &starts {
        assert!(computer.answer(start, None));
    }
    let mut changes = Changes::default();
    // The unrestricted first page is the same before and after a file of
    // project "older" changed below it.
    for _ in 0..2 {
        assert!(!changes.changed(&hint(Op::CoreArtifactListForUserWatch, "same")));
        assert!(computer.poll().is_empty());
    }
    let then = Instant::now()
        .checked_sub(REREAD)
        .expect("the clock has run as long as REREAD");
    for listing in computer.lists.by_agent.values_mut() {
        listing.asked = Some(then);
    }
    let again = computer.poll();
    assert_eq!(
        keys_of(&again),
        [
            (project("newer"), Fetch::Fresh(1)),
            (project("older"), Fetch::Fresh(1)),
        ]
    );
}

/// A list let go and asked again begins a new read at once, and the answer
/// of the read let go is dropped whether it comes before or after the new
/// one's.
#[test]
fn an_answer_for_a_list_let_go_and_asked_again_is_dropped() {
    for old_answers_first in [true, false] {
        let mut computer = Computer::default();
        let one = projects(&["a"]);
        computer.show(&one);
        let old = computer.poll().remove(0);
        assert_eq!(computer.show(&HashSet::new()), [old.ticket]);
        computer.show(&one);
        let new = computer.poll().remove(0);
        assert_eq!(new.key, old.key);
        assert_ne!(new.ticket, old.ticket);
        if old_answers_first {
            assert!(!computer.answer(&old, Some("old")));
            assert!(!computer.lists.by_agent[&old.key].read);
            assert!(computer.answer(&new, None));
        } else {
            assert!(computer.answer(&new, None));
            assert!(!computer.answer(&old, Some("old")));
        }
        let listing = &computer.lists.by_agent[&new.key];
        assert!(listing.read);
        assert!(!listing.continues(), "the old read's cursor was dropped");
    }
}

/// Two windows share list b. When the first window stops showing it, the
/// read of b the second still shows goes on and is taken; only a's read is
/// let go, and b is not read twice.
#[test]
fn a_list_another_window_still_shows_keeps_its_read_when_one_window_leaves() {
    let mut computer = Computer::default();
    let first: HashSet<String> = projects(&["a", "b"]);
    let second: HashSet<String> = projects(&["b", "c"]);
    computer.show(&first.union(&second).cloned().collect());
    let starts = computer.poll();
    assert_eq!(starts.len(), 3);
    let gone = computer.show(&second);
    let a = starts
        .iter()
        .find(|start| start.key == project("a"))
        .unwrap();
    assert_eq!(gone, [a.ticket]);
    assert!(computer.poll().is_empty(), "b and c are not read again");
    for start in &starts {
        assert_eq!(computer.answer(start, None), start.key != project("a"));
    }
    assert!(computer.poll().is_empty());
}

/// A watch of the one list in sight asks for its loaded pages again: that
/// read takes a turn like any other, and never one of a list being read.
#[test]
fn a_watchs_read_takes_a_turn_and_waits_for_the_lists_own_read() {
    let mut computer = Computer::default();
    let one = projects(&["a"]);
    computer.show(&one);
    let first = computer.poll().remove(0);
    assert_eq!(
        computer.lists.place_start(&first.key, Fetch::Fresh(2)),
        None
    );
    assert!(computer.answer(&first, None));
    let again = computer
        .lists
        .place_start(&first.key, Fetch::Fresh(2))
        .expect("a turn");
    assert_eq!(again.fetch, Fetch::Fresh(2));
    assert_eq!(
        computer
            .lists
            .place_start(&project("elsewhere"), Fetch::Fresh(1)),
        None,
        "only a list in sight"
    );
}

/// What one of the unrestricted list's two watches shows says something
/// changed only against what that same watch showed before, across the
/// watch going down and opening again.
#[test]
fn the_unrestricted_pair_says_a_change_only_against_its_own_last_digest() {
    let mut changes = Changes::default();
    let artifacts = Op::CoreArtifactListForUserWatch;
    let reviews = Op::CoreReviewListForUserWatch;
    let snapshot =
        |op, digest: &str| SnapshotEvent::Versioned(op, page(None), Vec::new(), digest.into());
    assert!(!changes.changed(&snapshot(artifacts, "x")));
    assert!(!changes.changed(&snapshot(reviews, "y")));
    assert!(!changes.changed(&hint(reviews, "y")));
    assert!(!changes.changed(&SnapshotEvent::WatchDown(artifacts, None)));
    assert!(
        !changes.changed(&snapshot(artifacts, "x")),
        "nothing changed meanwhile"
    );
    assert!(changes.changed(&hint(artifacts, "z")));
    assert!(!changes.changed(&SnapshotEvent::WatchStopped(artifacts)));
    assert!(changes.changed(&snapshot(reviews, "x")));
}

/// Show more asked while the list's first page is read waits for that read
/// and then reads the page after it. One asked of a list that has ended, or
/// of a list out of sight, is forgotten.
#[test]
fn show_more_waits_for_the_first_page_and_is_forgotten_where_the_list_ends() {
    let mut computer = Computer::default();
    computer.show(&projects(&["a"]));
    let first = computer.poll().remove(0);
    assert!(!computer.lists.place_more_pending(&project("a")));
    computer
        .lists
        .place_more(&[project("a"), project("out of sight")]);
    assert!(computer.poll().is_empty());
    assert!(computer.lists.place_more_pending(&project("a")));
    assert!(!computer.lists.place_more_pending(&project("out of sight")));
    assert!(computer.answer(&first, Some("a-2")));
    let next = computer.poll();
    assert_eq!(
        keys_of(&next),
        [(project("a"), Fetch::Next(Some("a-2".into()), None))]
    );
    assert!(computer.lists.place_more_pending(&project("a")));
    assert!(computer.answer(&next[0], None));
    assert!(!computer.lists.place_more_pending(&project("a")));
    computer.lists.place_more(&[project("a")]);
    assert!(computer.poll().is_empty(), "the list has ended");
    assert!(!computer.lists.place_more_pending(&project("a")));
    computer.show(&projects(&["a", "out of sight"]));
    let starts = computer.poll();
    assert_eq!(
        keys_of(&starts),
        [(project("out of sight"), Fetch::Fresh(1))],
        "nothing was kept for a list out of sight"
    );
}
