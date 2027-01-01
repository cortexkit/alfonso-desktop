//! Who the Sessions list holds, what it reads for them, and which windows
//! it redraws.

use alfonso_core::panes::rail::Choice;

use super::*;

/// Window 1 shows the Sessions list.
fn showing() -> Rig {
    let mut rig = Rig::new();
    rig.show_sessions(1, true);
    rig
}

#[test]
fn nothing_is_listed_and_the_list_loads_until_the_directory_names_this_computer() {
    let mut rig = Rig::new();
    rig.directory_names(None);
    let a = rig.pair("fa", A);
    rig.show_sessions(1, true);
    rig.settle();
    let rail = rig.rail(1).expect("the window's list");
    assert!(!rail.identified, "still loading");
    assert!(rail.owners.is_empty(), "nothing listed");
    assert_eq!(a.script.sent(), Vec::<String>::new());
    // The next read names this computer: A is listed and read.
    rig.directory_names(Some(HERE));
    rig.show_sessions(1, false);
    rig.frames(2);
    rig.show_sessions(1, true);
    rig.until("A's first page", |_| a.script.lists() == 1);
    let rail = rig.rail(1).unwrap();
    assert!(rail.identified);
    assert_eq!(
        rail.owners.keys().map(OwnerKey::as_str).collect::<Vec<_>>(),
        [HERE, A]
    );
}

#[test]
fn a_paired_computer_gets_one_watch_then_one_whole_list_even_under_a_project_filter() {
    let mut rig = Rig::new();
    rig.rt.update(|s, _| {
        s.windows.first_mut().rail_list.choices = vec![Choice::Project("proj_example".into())];
    });
    let a = rig.pair("fa", A);
    a.script.set_rows(vec![row(A, "Studio", "a1")]);
    rig.show_sessions(1, true);
    rig.until("A's rows", |rig| rig.rows(1, A) == ["a1"]);
    rig.settle();
    let sent = a.script.sent();
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[0].starts_with("session.watch"), "{sent:?}");
    assert_eq!(a.script.list_params(), [json!({"limit": 50})]);
    assert_eq!(rig.status(1, A), Some(ScopeStatus::Complete));
    assert_eq!(rig.record(A), [Standing::Bound]);
    // This computer is listed, but no local connection reaches it here.
    assert_eq!(rig.record(HERE), [Standing::Unavailable]);
}

#[test]
fn a_continuation_omits_the_project_and_echoes_the_cursor() {
    let mut rig = showing();
    let a = Recorder::new();
    a.script
        .queue_page(page(&[row(A, "Studio", "a1")], Some("opaque-cursor")));
    a.script.queue_page(rows_of(A, "Studio", &["a2"]));
    rig.inventory(&[("fa", Some(A))]);
    rig.link("fa", Some(&a));
    rig.until("both pages", |rig| rig.rows(1, A) == ["a1", "a2"]);
    assert_eq!(
        a.script.list_params(),
        [
            json!({"limit": 50}),
            json!({"cursor": "opaque-cursor", "limit": 50}),
        ]
    );
}

#[test]
fn two_computers_with_one_name_are_read_apart_and_their_rows_never_cross() {
    let mut rig = showing();
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", "same")]);
    // B's page carries one row the service attributes to A.
    b.script
        .set_rows(vec![row(B, "Studio", "same"), row(A, "Studio", "from-a")]);
    rig.until("both computers' rows", |rig| {
        rig.rows(1, A) == ["same"] && rig.rows(1, B) == ["same"]
    });
    rig.settle();
    assert_eq!(rig.rows(1, A), ["same"]);
    assert_eq!(rig.rows(1, B), ["same"]);
    assert_eq!((a.script.watches(), b.script.watches()), (1, 1));
    assert_ne!(rig.sequence(A), rig.sequence(B));
}

#[test]
fn an_offline_computer_stays_listed_with_its_rows_out_of_date_and_no_other_is_asked() {
    let mut rig = showing();
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    a.script.set_rows(vec![row(A, "Studio", "a1")]);
    b.script.set_rows(vec![row(B, "Desk", "b1")]);
    rig.until("both computers' rows", |rig| {
        rig.rows(1, A) == ["a1"] && rig.rows(1, B) == ["b1"]
    });
    let (a_sent, b_sent) = (a.script.sent(), b.script.sent());
    rig.link("fb", None);
    rig.until("B out of date", |rig| {
        rig.status(1, B) == Some(ScopeStatus::Stale)
    });
    rig.settle();
    assert_eq!(rig.rows(1, B), ["b1"], "B's rows stay, out of date");
    assert!(!rig.rail(1).unwrap().owners[&key(B)].bound);
    assert_eq!(rig.record(B), [Standing::Bound, Standing::Unavailable]);
    assert_eq!(a.script.sent(), a_sent, "A is not asked for B");
    assert_eq!(b.script.sent(), b_sent);
    assert_eq!(a.open_watches(), 1);
    assert_eq!(rig.rows(1, A), ["a1"]);
    assert_eq!(rig.status(1, A), Some(ScopeStatus::Complete));
}

#[test]
fn a_silent_watch_is_given_up_at_its_deadline_and_opened_again_without_spinning() {
    let mut rig = showing();
    let a = Recorder::new();
    a.script.hold_silent(true);
    rig.inventory(&[("fa", Some(A))]);
    rig.link("fa", Some(&a));
    rig.until("A's watch", |_| a.script.watches() == 1);
    rig.settle();
    assert_eq!(a.script.lists(), 0, "no page before the first notice");
    let due = rig.host().wake.as_ref().map(|(at, _)| *at);
    assert!(due.is_some(), "one wake for the watch's deadline");
    // Past the deadline, the watch is given up and the next one is held back.
    rig.rt
        .update(|s, _| s.data.quick_sessions.ahead = Duration::from_secs(21));
    rig.until("A's watch given up", |rig| {
        rig.host().wake.as_ref().map(|(at, _)| *at) != due
    });
    // Looked at here, not after the wait below: the pause is one real second,
    // and on a slow computer that wait takes longer.
    assert_eq!(a.script.watches(), 1, "nothing sent while held back");
    // On a busy computer the last answers still wake the window now, but they
    // come to an end. A loop goes on waking it.
    let quiet_by = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let wakes = rig.wakes.load(Ordering::SeqCst);
        rig.settle();
        if rig.wakes.load(Ordering::SeqCst) - wakes <= 1 {
            break;
        }
        assert!(
            std::time::Instant::now() < quiet_by,
            "a wake loop while held back"
        );
    }
    a.script.hold_silent(false);
    let opened = a.script.watches();
    rig.rt
        .update(|s, _| s.data.quick_sessions.ahead = Duration::from_secs(600));
    rig.until("A read again", |_| a.script.lists() == 1);
    assert_eq!(a.script.watches(), opened + 1);
}

#[test]
fn a_change_taken_in_one_window_redraws_the_other() {
    let mut rig = showing();
    rig.rt.update(|s, _| {
        s.open_test_window("second");
        let id = s.windows.id(Some("second")).unwrap();
        s.windows.get_mut(id).on_screen = true;
        s.windows.get_mut(id).quick_sessions.sessions = true;
    });
    let a = rig.pair("fa", A);
    a.script.set_rows(vec![row(A, "Studio", "a1")]);
    rig.until("both windows' rows", |rig| {
        rig.rows(1, A) == ["a1"] && rig.rows(2, A) == ["a1"]
    });
    rig.settle();
    let before = rig.rail(2).unwrap().revision;
    a.script
        .set_rows(vec![row(A, "Studio", "a1"), row(A, "Studio", "a2")]);
    a.notice(&json!({"version": 1, "changed": ["a2"]}));
    // Only the first window polls; the second's list moves with it.
    rig.until("the second window's new row", |rig| {
        rig.rows(2, A) == ["a1", "a2"]
    });
    assert!(rig.rail(2).unwrap().revision > before);
}

#[test]
fn a_change_only_the_list_shows_asks_for_a_redraw_and_a_steady_poll_does_not() {
    let mut rig = Rig::new();
    rig.settle();
    assert!(!rig.poll_once(), "nothing shown, nothing changed");
    rig.show_sessions(1, true);
    // The window now holds an empty, loading list: no link changed, but
    // what it shows did.
    assert!(rig.poll_once(), "the new list is drawn");
    assert!(!rig.poll_once());
    rig.until("this computer listed", |rig| {
        rig.rail(1).is_some_and(|rail| rail.identified)
    });
    rig.settle();
    assert!(!rig.poll_once(), "a steady list is not drawn again");
    assert!(!rig.poll_once());
    // Leaving the list is drawn too.
    rig.show_sessions(1, false);
    assert!(rig.poll_once());
    assert!(!rig.poll_once());
}

#[test]
fn a_link_seen_before_the_list_was_ever_shown_never_reads_the_computer_named_next() {
    let mut rig = Rig::new();
    let link = rig.pair("fa", A);
    rig.settle();
    // Nothing has asked for the list: no driver and no window state.
    assert!(rig.host().driver.is_none());
    assert!(rig.rail(1).is_none());
    // The pairing now names B over the link made for A.
    rig.inventory(&[("fa", Some(B))]);
    rig.settle();
    rig.show_sessions(1, true);
    rig.until("B listed", |rig| rig.record(B) == [Standing::Unavailable]);
    rig.settle();
    assert_eq!(rig.record(B), [Standing::Unavailable]);
    assert!(rig.record(A).is_empty(), "A was never listed");
    assert_eq!(link.script.sent(), Vec::<String>::new());
}
