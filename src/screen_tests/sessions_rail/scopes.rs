//! What a selection keeps or loses as the computers under it change. A
//! computer that is still listed but can't be read now keeps every
//! window's selection of its rows; one that leaves the list takes them
//! from every window, without taking any row as deleted, and they don't
//! come back with it. Also what the list says in place of rows while a
//! computer's sessions can't all be known.

use alfonso_core::panes::quick_sessions::ScopeStatus;
use alfonso_fed::{PairedComputer as Pairing, RuntimeState};
use subc_client_rs::ConnectionState;

use super::selection::{open_second, select_in, window_selection};
use super::*;
use crate::rail::sessions::{EMPTY, READING};
use crate::source::connection;
use crate::source::desktop_account::Driver as Account;
use crate::source::quick_sessions::Standing;
use crate::source::quick_sessions::recorders::page;
use crate::source::quick_sessions::tests::{C, HERE};

/// B's row "b1" selected in window 1, by a press on it.
fn b1_selected() -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    b1_selected_after(|_| {})
}

/// [`b1_selected`], with `before` run on the window before A and B are
/// paired.
fn b1_selected_after(before: impl FnOnce(&mut Rig)) -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    let (mut rig, a, b) = usual_after((1280., 800.), before);
    click_row(&mut rig.rt, B, "b1");
    assert_eq!(selection(&rig), Some(row_key_of(B, "b1")));
    (rig, a, b)
}

/// The selection and the row it names stay, while B is listed but has no
/// link, and again once it has one.
fn kept(rig: &mut Rig, case: &str) {
    rig.settle();
    assert_eq!(selection(rig), Some(row_key_of(B, "b1")), "{case}");
    assert_eq!(item_selected(&rig.rt), [key_of(B, "b1")], "{case}");
    assert!(!rig.record(B).contains(&Standing::Exit), "{case}");
}

#[test]
fn a_computer_out_of_reach_keeps_the_selection_of_its_row() {
    // Offline, and back: a break in the connection only.
    let (mut rig, _, b) = b1_selected();
    rig.link("fb", None);
    rig.until("B out of date", |rig| {
        rig.status(1, B) == Some(ScopeStatus::Stale)
    });
    kept(&mut rig, "offline");
    rig.link("fb", Some(&b));
    rig.until("B read again", |_| b.script.lists() == 2);
    kept(&mut rig, "connection back");

    // Paired again under a new fingerprint in one account change.
    let (mut rig, _, _) = b1_selected();
    let again = Recorder::new();
    again.script.set_rows(vec![session(
        &rig,
        (B, "Workshop"),
        "b1",
        Some("Check the notes"),
        "/w/notes",
        5,
    )]);
    rig.inventory(&[("fa", Some(A)), ("gb", Some(B))]);
    rig.link("gb", Some(&again));
    rig.until("B read over its new pairing", |_| again.script.lists() == 1);
    kept(&mut rig, "re-paired");

    // Still claimed but no longer proven: two pairings name B.
    let (mut rig, _, _) = b1_selected();
    let twin = Recorder::new();
    rig.inventory(&[("fa", Some(A)), ("fb", Some(B)), ("fc", Some(B))]);
    rig.link("fc", Some(&twin));
    rig.until("B unproven", |rig| {
        rig.record(B).last() == Some(&Standing::Unavailable)
    });
    kept(&mut rig, "claimed twice");
    assert_eq!(twin.script.sent(), Vec::<String>::new());
}

/// Tells the app its own connection dropped or came back, as the
/// connection watch does.
fn report(rig: &Rig, state: ConnectionState) {
    let live = rig.rt.state.live.as_ref().unwrap();
    live.queue_for_test(move |data| connection::connection_changed(data, state));
}

/// This computer's row "h1" selected in window 1, read over the app's own
/// connection.
fn h1_selected() -> Rig {
    let mut rig = Rig::with_service_sized((1280., 800.));
    // The stand-in daemon has the row before the list is first read.
    let row = session(&rig, (HERE, "Here"), "h1", Some("Here"), "/w/here", 1);
    rig.service().script.set_rows(vec![row]);
    press_switch(&mut rig, SESSIONS);
    rig.until("this computer's row", |rig| {
        drawn(rig) == [key_of(HERE, "h1")]
    });
    click_row(&mut rig.rt, HERE, "h1");
    assert_eq!(selection(&rig), Some(row_key_of(HERE, "h1")));
    rig
}

fn here_kept(rig: &mut Rig, case: &str) {
    rig.settle();
    assert_eq!(selection(rig), Some(row_key_of(HERE, "h1")), "{case}");
    assert_eq!(item_selected(&rig.rt), [key_of(HERE, "h1")], "{case}");
}

#[test]
fn this_computer_out_of_reach_keeps_the_selection_of_its_row() {
    // A pairing claims this computer's id: neither may read it.
    let mut rig = h1_selected();
    let impostor = rig.pair("fx", HERE);
    rig.until("this computer unbound", |rig| rig.sequence(HERE).is_none());
    here_kept(&mut rig, "claimed by a pairing");
    rig.inventory(&[]);
    rig.until("read again", |rig| rig.service().script.lists() == 2);
    here_kept(&mut rig, "claim gone");
    assert_eq!(impostor.script.sent(), Vec::<String>::new());

    // The app's own connection drops and comes back on a new epoch.
    let mut rig = h1_selected();
    let epoch = rig.service().consumer.current_epoch();
    rig.service().disconnect();
    report(&rig, ConnectionState::Dropped);
    rig.until("this computer unbound", |rig| rig.sequence(HERE).is_none());
    here_kept(&mut rig, "dropped");
    rig.service().reconnect();
    let consumer = rig.service().consumer.clone();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while consumer.current_epoch() == epoch {
        assert!(std::time::Instant::now() < deadline, "no reconnect");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    report(
        &rig,
        ConnectionState::Restored {
            epoch: consumer.current_epoch(),
        },
    );
    rig.until("read again", |rig| rig.service().script.lists() == 2);
    here_kept(&mut rig, "reconnected");
}

/// Window 1 and a second window select B's "b1"; the second then shows its
/// Fonsos; a third selects A's "a1". `before` runs before A and B are
/// paired.
fn three_selections(before: impl FnOnce(&mut Rig)) -> (Rig, Arc<Recorder>, Arc<Recorder>) {
    let (mut rig, a, b) = b1_selected_after(before);
    open_second(&mut rig, "w2");
    assert!(select_in(&mut rig, "w2", &row_key_of(B, "b1")));
    open_second(&mut rig, "w3");
    assert!(select_in(&mut rig, "w3", &row_key_of(A, "a1")));
    rig.rt.update(|s, _| {
        let id = s.windows.id(Some("w2")).unwrap();
        s.windows.get_mut(id).quick_sessions.sessions = false;
    });
    rig.settle();
    assert_eq!(window_selection(&rig, "w2"), Some(row_key_of(B, "b1")));
    (rig, a, b)
}

/// B left the list: no window keeps its selection, A's stays, no row was
/// taken as deleted and none of B's rows is shown.
fn cleared(rig: &mut Rig, case: &str) {
    rig.until(case, |rig| rig.record(B).last() == Some(&Standing::Exit));
    rig.settle();
    assert_eq!(selection(rig), None, "{case}");
    assert_eq!(window_selection(rig, "w2"), None, "{case}");
    assert_eq!(
        window_selection(rig, "w3"),
        Some(row_key_of(A, "a1")),
        "{case}"
    );
    assert!(item_selected(&rig.rt).is_empty(), "{case}: moved to no row");
    assert!(
        drawn(rig).iter().all(|key| !key.contains(B)),
        "{case}: B's rows go"
    );
    assert!(
        rig.host().engine().row(&row_key_of(B, "b1")).is_some(),
        "{case}: no deletion"
    );
}

/// B is back in the list, read again, and no window has its selection back.
fn not_restored(rig: &mut Rig, b: &Recorder, lists: usize, case: &str) {
    rig.until(case, |rig| {
        b.script.lists() > lists && drawn(rig).contains(&key_of(B, "b1"))
    });
    rig.settle();
    assert_eq!(selection(rig), None, "{case}");
    assert_eq!(window_selection(rig, "w2"), None, "{case}");
    assert!(item_selected(&rig.rt).is_empty(), "{case}");
}

#[test]
fn a_removed_pairing_takes_the_selection_from_every_window_for_good() {
    let (mut rig, _, b) = three_selections(|_| {});
    rig.inventory(&[("fa", Some(A))]);
    cleared(&mut rig, "B's pairing removed");
    let lists = b.script.lists();
    rig.inventory(&[("fa", Some(A)), ("fb", Some(B))]);
    not_restored(&mut rig, &b, lists, "B paired again");
}

#[test]
fn another_computer_on_bs_pairing_takes_the_selection_from_every_window() {
    let (mut rig, _, _) = three_selections(|_| {});
    rig.inventory(&[("fa", Some(A)), ("fb", Some(C))]);
    cleared(&mut rig, "B's pairing names C");
}

#[test]
fn bs_pairing_dropped_and_back_in_one_batch_takes_the_selection_for_good() {
    // The account the test drives is in place before anything is paired.
    let (mut rig, _, b) = three_selections(|rig| {
        rig.rt.update(|s, _| {
            s.panes.computers.account = Account::for_test(RuntimeState::NotJoined { reason: None });
        });
    });
    let pairing = |fingerprint: &str, machine: &str| Pairing {
        fingerprint: fingerprint.to_owned(),
        box_id: Some(machine.to_owned()),
    };
    let lists = b.script.lists();
    let batch = vec![
        vec![pairing("fa", A)],
        vec![pairing("fa", A), pairing("fb", B)],
    ];
    rig.rt.update(move |s, _| {
        for computers in batch {
            s.panes
                .computers
                .account
                .queue_inventory_for_test(computers);
        }
    });
    // The drop and the return land in one account drain: B leaves the list
    // and is listed again in one pass, so its rows are back at once.
    rig.until("dropped and back", |rig| {
        rig.record(B).contains(&Standing::Exit)
    });
    not_restored(&mut rig, &b, lists, "read again");
    assert_eq!(window_selection(&rig, "w3"), Some(row_key_of(A, "a1")));
    assert!(rig.host().engine().row(&row_key_of(B, "b1")).is_some());
}

/// Window 1 shows its Fonsos while a watch, held by the second window,
/// retires B's "b1": back on Sessions, window 1 has no selection, and the
/// third window keeps A's.
#[test]
fn a_row_retired_while_a_window_shows_its_fonsos_leaves_no_selection_there() {
    let (mut rig, _, b) = b1_selected();
    open_second(&mut rig, "w2");
    open_second(&mut rig, "w3");
    assert!(select_in(&mut rig, "w3", &row_key_of(A, "a1")));
    press_switch(&mut rig, FONSOS);
    rig.settle();
    b.script.set_rows(vec![session(
        &rig,
        (B, "Workshop"),
        "same",
        Some("Same on B"),
        "/w/notes",
        40,
    )]);
    b.notice(&json!({"version": 1, "deleted": ["b1"]}));
    rig.until("b1 retired", |rig| {
        rig.rail(2)
            .is_some_and(|rail| rail.rows.iter().all(|line| line.key != row_key_of(B, "b1")))
    });
    rig.settle();
    press_switch(&mut rig, SESSIONS);
    rig.until("the list again", |rig| listed(rig).len() == 3);
    assert_eq!(selection(&rig), None);
    assert!(item_selected(&rig.rt).is_empty());
    assert_eq!(window_selection(&rig, "w3"), Some(row_key_of(A, "a1")));
}

/// A's list ends with a row the service attributes to B: that row is no
/// row of A's and none of B's, A's own rows stay as the engine has them,
/// and the list is in part, so A's rows it no longer names are not taken
/// as gone. While the read runs, the last finished status stands.
#[test]
fn a_page_naming_another_computer_keeps_what_the_list_knew() {
    let mut rig = Rig::with_service_sized((1280., 800.));
    let here =
        |rig: &Rig, id: &str, minutes| session(rig, (HERE, "Here"), id, Some(id), "/here", minutes);
    // The stand-in daemon has the rows before the list is first read.
    let first = vec![here(&rig, "h1", 1), here(&rig, "h0", 2)];
    rig.service().script.set_rows(first);
    press_switch(&mut rig, SESSIONS);
    let b = rig.pair("fb", B);
    b.script.set_rows(vec![session(
        &rig,
        (B, "Workshop"),
        "b1",
        Some("B's"),
        "/b",
        3,
    )]);
    rig.until("both computers read", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::Complete) && listed(rig).len() == 3
    });
    rig.settle();
    let b_sent = b.script.sent();
    // The next read is held while it runs.
    rig.service().script.hold_lists(true);
    let foreign = session(&rig, (B, "Workshop"), "x", Some("from B"), "/b", 0);
    let terminal = vec![here(&rig, "h1", 1), here(&rig, "h2", 0), foreign];
    rig.service().script.queue_page(page(&terminal, None));
    rig.service()
        .notice(json!({"version": 1, "changed": ["h2"]}));
    rig.until("the read sent", |rig| rig.service().script.lists() == 2);
    rig.settle();
    assert_eq!(
        rig.status(1, HERE),
        Some(ScopeStatus::Complete),
        "still the last"
    );
    rig.service().script.hold_lists(false);
    rig.service().release();
    rig.until("the read finished", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::IncompleteOrFailed)
    });
    rig.until("the new row", |rig| {
        listed(rig).contains(&key_of(HERE, "h2"))
    });
    rig.settle();
    let mut shown = listed(&rig);
    shown.sort();
    let mut expected = vec![
        key_of(HERE, "h0"),
        key_of(HERE, "h1"),
        key_of(HERE, "h2"),
        key_of(B, "b1"),
    ];
    expected.sort();
    assert_eq!(shown, expected, "no row x, and h0 not taken as gone");
    assert_eq!(b.script.sent(), b_sent, "nothing changes for B");
    assert_eq!(rig.status(1, B), Some(ScopeStatus::Complete));
}

/// The rows window 1 holds, as the keys of their rows, newest first.
fn listed(rig: &Rig) -> Vec<String> {
    rig.rail(1)
        .map(|rail| rail.rows.iter().map(|line| row_key(&line.key)).collect())
        .unwrap_or_default()
}

/// The list says "No sessions yet" only once every computer it lists was
/// read in full with no row; a page naming only another computer's row
/// leaves the list blank.
#[test]
fn only_clean_reads_with_no_rows_are_empty() {
    let mut rig = Rig::with_service_sized((1280., 800.));
    press_switch(&mut rig, SESSIONS);
    let a = rig.pair("fa", A);
    rig.until("both read", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::Complete)
            && rig.status(1, A) == Some(ScopeStatus::Complete)
    });
    rig.settle();
    assert_eq!(notice(&rig.rt).as_deref(), Some(EMPTY));
    let foreign = session(&rig, (B, "Workshop"), "x", Some("from B"), "/b", 0);
    a.script.set_rows(vec![foreign]);
    a.notice(&json!({"version": 1, "changed": ["x"]}));
    rig.until("A read in part", |rig| {
        rig.status(1, A) == Some(ScopeStatus::IncompleteOrFailed)
    });
    rig.settle();
    assert!(drawn(&rig).is_empty(), "no row for A");
    assert_eq!(notice(&rig.rt), None, "not empty");
    assert!(element(&rig.rt, LIST).is_some());
}

#[test]
fn an_unreadable_local_list_answer_stays_blank_without_an_update_notice() {
    let mut rig = Rig::with_service();
    rig.service()
        .script
        .queue_page(json!({"result": {"sessions": null}}));
    press_switch(&mut rig, SESSIONS);
    rig.until("the malformed local list answer", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::IncompleteOrFailed)
    });
    assert!(element(&rig.rt, LIST).is_some());
    assert!(notice(&rig.rt).is_none());
}

/// Before the directory names this computer, the list is loading: it
/// never says that there are no sessions. It uses the Fonso list's own
/// words: why the app's connection is down, or else that it is reading.
#[test]
fn a_list_with_no_id_for_this_computer_is_still_loading() {
    let mut rig = Rig::sized((1280., 800.));
    rig.directory_names(None);
    press_switch(&mut rig, SESSIONS);
    let a = rig.pair("fa", A);
    rig.settle();
    assert!(!rig.rail(1).unwrap().identified);
    let alfonso_core::wire::Link::Unavailable(why) = (*rig.rt.state.data.link).clone() else {
        panic!("a test window has no daemon");
    };
    assert_eq!(notice(&rig.rt), Some(why));
    rig.rt
        .update(|s, _| *s.data.link = alfonso_core::wire::Link::Connecting);
    settle(&mut rig.rt, 2);
    assert_eq!(notice(&rig.rt).as_deref(), Some(READING));
    assert_eq!(a.script.sent(), Vec::<String>::new());
}
