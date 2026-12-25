//! What becomes of a Save, and of its answer, when the Fonso moves to the
//! other computer and back or its computer is reached over another
//! connection. Before and after, the computer, the Fonso, the skills with
//! their ids and names, and every revision are the same: only the app knows
//! that the connection is another one.

use super::*;

/// How the connection to the Fonso's computer comes to be another one.
#[derive(Clone, Copy, Debug)]
enum Way {
    /// The Fonso is held on the other computer for a while.
    AwayAndBack,
    /// It stays where it is, and that computer is reached anew.
    Reconnected,
}

impl Page {
    /// This computer's client connects anew, or the workshop's link is lost
    /// and comes back.
    #[track_caller]
    fn reconnect(&mut self) {
        let old = self.watch_again();
        match self.on {
            On::Here => self.update(|s, _| {
                let client = s.live.as_ref().and_then(|live| live.consumer.get());
                let epoch = Some(client.expect("a client").current_epoch());
                assert_ne!(s.data.sign_ins_transport_epoch, epoch);
                s.data.sign_ins_transport_epoch = epoch;
            }),
            On::Workshop => {
                self.update(|s, _| link_workshop(s, None));
                self.until("the lost link", |page| {
                    page.rt.state.data.waiting_to_write(&page.agent)
                });
                let holder = self.holder.clone();
                self.update(|s, _| link_workshop(s, Some(&holder)));
            }
        }
        self.frame();
        drop(old);
    }

    /// Has the connection become another one, `way`. While the Fonso is on
    /// the other computer, no press sends anything, to either one.
    #[track_caller]
    fn over_another(&mut self, way: Way, drawn: &KeptPress, case: &str) {
        let before = connection(&self.rt.state.data, &self.agent);
        match way {
            Way::AwayAndBack => {
                self.move_away();
                self.sends_nothing(drawn, case);
                self.move_back();
            }
            Way::Reconnected => self.reconnect(),
        }
        let now = connection(&self.rt.state.data, &self.agent);
        assert_ne!(now, before, "{case}");
    }

    /// Takes everything that has come for the window until Save's answer
    /// waits for the page, which hasn't seen it yet.
    #[track_caller]
    fn answer_waits(&mut self) {
        self.update(|s, _| {
            let deadline = Instant::now() + Duration::from_secs(10);
            while s.data.agent_dialogs.replies.is_empty() {
                assert!(Instant::now() < deadline, "the answer never came");
                let live = s.live.as_ref().unwrap();
                live.take(&mut s.data, &mut s.chat_files);
                std::thread::sleep(Duration::from_millis(1));
            }
        });
    }
}

/// Every answer a Save may get late, by a name for it.
fn answers() -> [(&'static str, Result<Vec<u8>, PairedError>); 4] {
    [
        ("saved", saved()),
        ("another inventory", refused("skill_inventory_stale")),
        ("no such source", refused("skill_source_unavailable")),
        ("lost", lost()),
    ]
}

#[test]
fn a_late_answer_after_a_move_from_here_and_back_only_lets_the_next_save_go() {
    late_answers(On::Here, Way::AwayAndBack);
}

#[test]
fn a_late_answer_after_a_move_from_the_workshop_and_back_only_lets_the_next_save_go() {
    late_answers(On::Workshop, Way::AwayAndBack);
}

#[test]
fn a_late_answer_over_this_computers_earlier_connection_only_lets_the_next_save_go() {
    late_answers(On::Here, Way::Reconnected);
}

#[test]
fn a_late_answer_over_the_workshops_earlier_link_only_lets_the_next_save_go() {
    late_answers(On::Workshop, Way::Reconnected);
}

/// The answer to a Save comes once the connection is another one, before the
/// Fonso is read over that one or after. Until then the read lets the person
/// change more but Save stays off, so that one Save at a time is out. The
/// answer, whatever it says, ends only that wait. The page says nothing of
/// it, keeps every change, and reads nothing again for it, and the revision
/// it names makes no later read too old. Nothing goes until a new press,
/// which is another request.
fn late_answers(on: On, way: Way) {
    for (name, answer) in answers() {
        for read_first in [true, false] {
            let case = format!("{on:?}, {way:?}, {name}, read first: {read_first}");
            late_answer(on, way, answer.clone(), read_first, &case);
        }
    }
}

fn late_answer(
    on: On,
    way: Way,
    answer: Result<Vec<u8>, PairedError>,
    read_first: bool,
    case: &str,
) {
    let mut page = Page::open(on);
    page.turn_tool_on();
    page.choose(FOLLOWS, "Search");
    let drawn = page.kept_press();
    page.answer_saves(answer);
    let answer = page.holder.pause_reply(CONFIGURE);
    let first = page.sends_once(case);
    let changes = [tool_on(), choice(FOLLOWS, "search")];
    page.check_sent(&first, &changes, 7, Some("A"));

    // The new watch starts by asking for one more read, so more than the
    // first has to wait.
    if !read_first {
        page.holder.hold_replies(READ);
    }
    page.over_another(way, &drawn, case);
    if !read_first {
        answer.send(()).unwrap();
        page.until("the end of the wait for it", |page| !page.saving());
        page.idle();
        assert_eq!(fresh(&page.rt.state, &page.agent), None, "{case}");
        assert!(!page.save_on(), "{case}: before the new read");
        page.holder.release_replies(READ);
        page.settled();
        page.choose(SAVED, "Pinned");
    } else {
        page.settled();
        page.choose(SAVED, "Pinned");
        assert_eq!(page.note().as_deref(), Some("3 changes"), "{case}");
        assert!(page.saving(), "{case}: the first is still out");
        page.sends_nothing(&drawn, case);
        let read = fresh(&page.rt.state, &page.agent);
        let reads = page.reads();
        answer.send(()).unwrap();
        page.until("the end of the wait for it", |page| !page.saving());
        page.idle();
        assert_eq!(fresh(&page.rt.state, &page.agent), read, "{case}");
        assert_eq!(page.reads(), reads, "{case}: read again for it");
    }
    assert!(page.page_open(), "{case}: it closed for an old answer");
    assert_eq!(page.note().as_deref(), Some("3 changes"), "{case}");
    assert!(page.save_on(), "{case}: the wait is over");
    assert_eq!(page.sent().len(), 1, "{case}: sent again by itself");

    page.hint(1);
    page.settled();
    let revision = page.draft().read().revision;
    assert_eq!(revision, Some(7), "{case}: too old after the late answer");
    assert_eq!(page.note().as_deref(), Some("3 changes"), "{case}");
    page.nothing_from(&drawn, case);

    page.answer_saves(saved());
    let again = page.sends_once(case);
    let changes = [
        tool_on(),
        choice(SAVED, "pinned"),
        choice(FOLLOWS, "search"),
    ];
    page.check_sent(&again, &changes, 7, Some("A"));
    assert_ne!(again["requestKey"], first["requestKey"], "{case}");
    assert!(!page.page_open(), "{case}: it did what was asked");
}

/// A Save was answered as done, and the connection becomes another one
/// before the page has seen that answer. It then neither closes for it nor
/// says anything of it. The next read shows the changes as saved, so nothing
/// is left to save, and nothing is sent. The same answer closes the page
/// where the connection stays as it was.
#[test]
fn a_success_the_page_has_not_seen_counts_only_over_its_own_connection() {
    for on in BOTH {
        for way in [None, Some(Way::AwayAndBack), Some(Way::Reconnected)] {
            let case = format!("{on:?}, {way:?}");
            let mut page = Page::open(on);
            page.turn_tool_on();
            page.choose(FOLLOWS, "Search");
            let drawn = page.kept_press();
            let answer = page.holder.pause_reply(CONFIGURE);
            page.sends_once(&case);
            page.make_saved();
            answer.send(()).unwrap();
            page.answer_waits();
            let Some(way) = way else {
                page.idle();
                assert!(!page.page_open(), "{case}: it did what was asked");
                continue;
            };
            page.over_another(way, &drawn, &case);
            page.settled();
            assert!(page.page_open(), "{case}: closed for an old answer");
            assert_eq!(page.draft().read().revision, Some(8), "{case}");
            assert_eq!(page.draft().change_count(), 0, "{case}");
            assert_eq!(page.note(), None, "{case}");
            page.sends_nothing(&drawn, &case);
            assert_eq!(page.sent().len(), 1, "{case}");
        }
    }
}

/// While the Fonso is on the other computer, Made of opened there starts
/// with none of the changes waiting on the page opened before, though the
/// Fonso, its skills and their revisions are the same. That page keeps its
/// changes for the computer it was opened for, and saves them there once the
/// Fonso is back and Save is pressed again.
#[test]
fn a_page_opened_where_the_fonso_went_has_none_of_the_changes() {
    for on in BOTH {
        let case = format!("{on:?}");
        let mut page = Page::open(on);
        page.turn_tool_on();
        page.choose(FOLLOWS, "Search");
        let drawn = page.kept_press();
        page.move_away();
        // The other computer keeps no watch open.
        let watch = page.watch.take();
        page.open_beside();
        assert_eq!(page.inventory(), "A", "{case}");
        assert_eq!(page.draft().change_count(), 0, "{case}");
        assert_eq!(page.note(), None, "{case}");
        assert!(!page.save_on(), "{case}");

        page.window = None;
        assert_eq!(page.draft().change_count(), 2, "{case}: its own page");
        page.sends_nothing(&drawn, &case);
        page.watch = watch;
        page.move_back();
        page.settled();
        assert_eq!(page.note().as_deref(), Some("2 changes"), "{case}");
        page.nothing_from(&drawn, &case);
        let sent = page.sends_once(&case);
        let changes = [tool_on(), choice(FOLLOWS, "search")];
        page.check_sent(&sent, &changes, 7, Some("A"));
    }
}
