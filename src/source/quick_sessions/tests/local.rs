//! This computer's own sessions, read over the app's own connection to a
//! stand-in daemon, and what a reconnect does to every computer's link.

use super::*;

/// The app's connection, as the directory and the Sessions list read it.
fn bound_conn(rig: &Rig, id: &str) -> Option<Conn> {
    rig.host()
        .bindings
        .iter()
        .find(|binding| binding.owner.as_str() == id)
        .map(|binding| binding.conn.clone())
}

/// Tells the app its connection dropped or came back, as the connection
/// watch does.
fn report(rig: &Rig, state: ConnectionState) {
    let live = rig.rt.state.live.as_ref().unwrap();
    live.queue_for_test(move |data| connection::connection_changed(data, state));
}

#[test]
fn the_directory_and_the_sessions_list_read_over_one_connection_and_epoch() {
    let mut rig = Rig::with_service();
    rig.show_sessions(1, true);
    rig.service().script.set_rows(vec![row(HERE, "Here", "h1")]);
    rig.until("this computer's rows", |rig| rig.rows(1, HERE) == ["h1"]);
    rig.settle();
    let service = rig.service();
    let Some(Conn::Here(reader)) = bound_conn(&rig, HERE) else {
        panic!("this computer is read over the local connection");
    };
    let live = rig.rt.state.live.as_ref().unwrap();
    let directory = live.consumer.get().unwrap();
    assert!(Arc::ptr_eq(&reader, directory));
    assert!(Arc::ptr_eq(&reader, &service.consumer));
    assert_eq!(
        rig.rt.state.data.sign_ins_transport_epoch,
        Some(reader.current_epoch())
    );
    assert!(service.directory_reads() >= 1);
    assert_eq!((service.script.watches(), service.script.lists()), (1, 1));
    assert_eq!(service.script.list_params(), [json!({"limit": 50})]);
    // A notice on this computer's watch is read over the same connection.
    service
        .script
        .set_rows(vec![row(HERE, "Here", "h1"), row(HERE, "Here", "h2")]);
    service.notice(json!({"version": 1, "changed": ["h2"]}));
    rig.until("the new row", |rig| rig.rows(1, HERE) == ["h1", "h2"]);
    assert_eq!(rig.service().script.lists(), 2);
}

#[test]
fn hiding_and_showing_again_on_one_connection_keeps_this_computer_bound_under_its_number() {
    let mut rig = Rig::with_service();
    rig.show_sessions(1, true);
    rig.until("this computer bound", |rig| {
        rig.service().script.lists() == 1
    });
    let sequence = rig.sequence(HERE).unwrap();
    rig.show_sessions(1, false);
    rig.until("no hold", |rig| rig.consumers() == 0);
    assert_eq!(rig.sequence(HERE), Some(sequence));
    rig.show_sessions(1, true);
    rig.frames(1);
    // Bound again in the poll that shows the list, before the directory
    // read that showing it sends can answer.
    assert_eq!(rig.sequence(HERE), Some(sequence));
    assert!(rig.rail(1).unwrap().owners[&key(HERE)].bound);
    rig.until("read again", |rig| rig.service().script.lists() == 2);
    assert_eq!(rig.sequence(HERE), Some(sequence));
    assert_eq!(rig.record(HERE), [Standing::Bound]);
}

#[test]
fn a_pairing_claiming_this_computers_id_leaves_it_listed_without_a_link_until_it_goes() {
    let mut rig = Rig::with_service();
    rig.show_sessions(1, true);
    rig.service().script.set_rows(vec![row(HERE, "Here", "h1")]);
    rig.until("this computer's rows", |rig| rig.rows(1, HERE) == ["h1"]);
    let first = rig.sequence(HERE).unwrap();
    let impostor = rig.pair("fx", HERE);
    rig.until("this computer unbound", |rig| rig.sequence(HERE).is_none());
    rig.settle();
    assert_eq!(rig.status(1, HERE), Some(ScopeStatus::Stale));
    assert_eq!(rig.rows(1, HERE), ["h1"]);
    assert_eq!(rig.record(HERE), [Standing::Bound, Standing::Unavailable]);
    assert_eq!(impostor.script.sent(), Vec::<String>::new());
    assert_eq!(rig.service().script.watches(), 1);
    rig.inventory(&[]);
    rig.until("this computer read again", |rig| {
        rig.service().script.lists() == 2
    });
    assert!(rig.sequence(HERE).unwrap() > first);
    assert_eq!(rig.service().script.watches(), 2);
}

#[test]
fn a_reconnect_holds_every_computer_until_the_new_connection_names_this_one() {
    let mut rig = Rig::with_service();
    rig.show_sessions(1, true);
    let a = rig.pair("fa", A);
    let b = rig.pair("fb", B);
    rig.until("every computer read", |rig| {
        [HERE, A, B]
            .iter()
            .all(|id| rig.status(1, id) == Some(ScopeStatus::Complete))
    });
    let before: Vec<u64> = [HERE, A, B]
        .iter()
        .map(|id| rig.sequence(id).unwrap())
        .collect();
    let epoch = rig.service().consumer.current_epoch();
    rig.service().disconnect();
    report(&rig, ConnectionState::Dropped);
    rig.until("every computer held", |rig| {
        [HERE, A, B].iter().all(|id| rig.sequence(id).is_none())
    });
    for id in [HERE, A, B] {
        assert_eq!(rig.status(1, id), Some(ScopeStatus::Stale), "{id}");
        assert_eq!(
            rig.record(id),
            [Standing::Bound, Standing::Unavailable],
            "{id}"
        );
    }
    rig.service().reconnect();
    let consumer = rig.service().consumer.clone();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while consumer.current_epoch() == epoch {
        assert!(std::time::Instant::now() < deadline, "no reconnect");
        thread::sleep(Duration::from_millis(5));
    }
    let epoch = consumer.current_epoch();
    report(&rig, ConnectionState::Restored { epoch });
    rig.until("every computer read again", |rig| {
        rig.service().script.lists() == 2 && a.script.lists() == 2 && b.script.lists() == 2
    });
    rig.settle();
    for (id, before) in [HERE, A, B].iter().zip(before) {
        assert!(rig.sequence(id).unwrap() > before, "{id}");
        assert_eq!(
            rig.record(id),
            [Standing::Bound, Standing::Unavailable, Standing::Bound],
            "{id}"
        );
    }
    assert_eq!(
        (
            rig.service().script.watches(),
            a.script.watches(),
            b.script.watches()
        ),
        (2, 2, 2)
    );
}

#[test]
fn a_loss_and_a_new_connection_taken_in_one_drain_still_replace_this_computers_link() {
    let mut rig = Rig::with_service();
    rig.show_sessions(1, true);
    rig.until("this computer read", |rig| {
        rig.status(1, HERE) == Some(ScopeStatus::Complete)
    });
    let first = rig.sequence(HERE).unwrap();
    let consumer = rig.service().consumer.clone();
    let epoch = consumer.current_epoch();
    rig.service().disconnect();
    report(&rig, ConnectionState::Dropped);
    rig.service().reconnect();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while consumer.current_epoch() == epoch {
        assert!(std::time::Instant::now() < deadline, "no reconnect");
        thread::sleep(Duration::from_millis(5));
    }
    let epoch = consumer.current_epoch();
    // Both reports wait in the change queue for the same poll.
    report(&rig, ConnectionState::Restored { epoch });
    rig.until("this computer read again", |rig| {
        rig.service().script.lists() == 2
    });
    rig.settle();
    assert!(rig.sequence(HERE).unwrap() > first);
    assert_eq!(rig.service().script.watches(), 2);
}

/// Shows the list with this computer's first page answered as `old-row`,
/// and keeps that answer back from the pass. Returns it with the sequence
/// number this computer was bound under.
fn first_page_kept_back(rig: &mut Rig) -> (Vec<Event>, u64) {
    let script = &rig.service().script;
    script.hold_lists(true);
    script.set_rows(vec![row(HERE, "Here", "old-row")]);
    rig.show_sessions(1, true);
    rig.until("the first page asked for", |rig| {
        rig.service().script.lists() == 1
    });
    let first = rig.sequence(HERE).unwrap();
    rig.stash();
    rig.service().release();
    rig.until("the first page's answer kept back", |rig| {
        rig.stashed() == 1
    });
    let kept = rig.take_stash();
    assert!(rig.rows(1, HERE).is_empty());
    (kept, first)
}

#[test]
fn an_answer_kept_back_on_one_connection_applies_when_handed_over_there() {
    let mut rig = Rig::with_service();
    let (kept, first) = first_page_kept_back(&mut rig);
    // Handed over on the connection it was asked on, it is this computer's.
    rig.restage(kept);
    rig.until("the kept page taken", |rig| {
        rig.rows(1, HERE) == ["old-row"]
    });
    assert_eq!(rig.sequence(HERE), Some(first));
    assert_eq!(rig.status(1, HERE), Some(ScopeStatus::Complete));
}

#[test]
fn an_answer_from_before_a_reconnect_is_ignored_and_the_new_connections_page_applies() {
    let mut rig = Rig::with_service();
    let (kept, first) = first_page_kept_back(&mut rig);
    let a = rig.pair("fa", A);
    a.script.set_rows(vec![row(A, "Studio", "a1")]);
    rig.until("A's rows", |rig| rig.rows(1, A) == ["a1"]);
    rig.service()
        .script
        .set_rows(vec![row(HERE, "Here", "new-row")]);
    let consumer = rig.service().consumer.clone();
    let epoch = consumer.current_epoch();
    rig.service().disconnect();
    report(&rig, ConnectionState::Dropped);
    rig.until("this computer held", |rig| rig.sequence(HERE).is_none());
    rig.service().reconnect();
    let deadline = std::time::Instant::now() + Duration::from_secs(10);
    while consumer.current_epoch() == epoch {
        assert!(std::time::Instant::now() < deadline, "no reconnect");
        thread::sleep(Duration::from_millis(5));
    }
    let epoch = consumer.current_epoch();
    report(&rig, ConnectionState::Restored { epoch });
    rig.until("the new connection's page asked for", |rig| {
        rig.service().script.lists() == 2
    });
    assert!(rig.sequence(HERE).unwrap() > first);
    // The old connection's answer lands only now, after the new link.
    rig.restage(kept);
    rig.settle();
    assert!(rig.rows(1, HERE).is_empty(), "the old page was not taken");
    assert_ne!(rig.status(1, HERE), Some(ScopeStatus::Complete));
    assert_eq!(rig.rows(1, A), ["a1"]);
    rig.service().script.hold_lists(false);
    rig.service().release();
    rig.until("the new page", |rig| rig.rows(1, HERE) == ["new-row"]);
    assert_eq!(rig.status(1, HERE), Some(ScopeStatus::Complete));
    assert_eq!(rig.rows(1, A), ["a1"], "only this computer's rows changed");
}

#[test]
fn with_no_sessions_list_shown_nothing_is_read_for_it() {
    let mut rig = Rig::with_service();
    let a = rig.pair("fa", A);
    rig.settle();
    assert!(!wants_directory(&rig.rt.state));
    assert_eq!(rig.service().script.sent(), Vec::<String>::new());
    assert_eq!(a.script.sent(), Vec::<String>::new());
    assert_eq!(rig.consumers(), 0);
}

#[test]
fn persona_choices_asked_for_from_cold_read_once_with_no_watch_and_again_once_on_refresh() {
    let mut rig = Rig::with_service();
    rig.rt.update(|s, _| {
        s.open_test_window("second");
        let id = s.windows.id(Some("second")).unwrap();
        s.windows.get_mut(id).on_screen = true;
    });
    rig.settle();
    assert_eq!(rig.service().script.sent(), Vec::<String>::new());
    rig.want_personas(&[HERE], &[]);
    rig.until("this computer's persona read", |rig| {
        rig.service().script.persona_reads() == 1
    });
    assert!(rig.service().directory_reads() >= 1);
    rig.settle();
    let service = rig.service();
    assert_eq!(service.script.persona_reads(), 1);
    assert_eq!((service.script.watches(), service.script.lists()), (0, 0));
    rig.want_personas(&[HERE], &[HERE]);
    rig.until("the second read", |rig| {
        rig.service().script.persona_reads() == 2
    });
    rig.settle();
    assert_eq!(rig.service().script.persona_reads(), 2);
    rig.want_personas(&[], &[]);
    rig.settle();
    assert!(!wants_directory(&rig.rt.state));
    assert_eq!(rig.service().script.persona_reads(), 2);
    assert_eq!(rig.service().script.watches(), 0);
}
