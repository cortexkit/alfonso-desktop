//! Which link each computer is read over, as links come, go and change
//! under it.

use super::*;

/// Window 1 shows the Sessions list of paired computer A, read once.
fn a_read() -> (Rig, Arc<Recorder>) {
    let mut rig = Rig::new();
    rig.show_sessions(1, true);
    let a = rig.pair("fa", A);
    a.script.set_rows(vec![row(A, "Studio", "a1")]);
    rig.until("A's rows", |rig| rig.rows(1, A) == ["a1"]);
    (rig, a)
}

#[test]
fn a_re_pair_under_a_new_fingerprint_replaces_the_link_and_keeps_the_computer() {
    let (mut rig, a) = a_read();
    let first = rig.sequence(A).unwrap();
    let again = Recorder::new();
    again.script.set_rows(vec![row(A, "Studio", "a1")]);
    // One account change: the old pairing goes as the new one comes.
    rig.inventory(&[("ga", Some(A))]);
    rig.link("ga", Some(&again));
    rig.until("A read over its new pairing", |_| again.script.lists() == 1);
    rig.settle();
    assert!(!rig.record(A).contains(&Standing::Exit));
    assert!(rig.sequence(A).unwrap() > first);
    assert_eq!(again.script.watches(), 1);
    assert_eq!((a.script.watches(), a.script.lists()), (1, 1));
    assert_eq!(rig.rows(1, A), ["a1"]);
}

#[test]
fn a_link_withdrawn_and_given_back_is_a_replacement_with_one_new_watch() {
    let (mut rig, a) = a_read();
    let first = rig.sequence(A).unwrap();
    rig.link("fa", None);
    rig.until("A out of date", |rig| {
        rig.status(1, A) == Some(ScopeStatus::Stale)
    });
    assert!(rig.host().rejected.is_empty(), "withheld, not refused");
    rig.link("fa", Some(&a));
    rig.until("A read again", |_| a.script.lists() == 2);
    rig.settle();
    assert!(rig.sequence(A).unwrap() > first);
    assert_eq!(a.script.watches(), 2);
    assert_eq!(a.open_watches(), 1);
}

#[test]
fn a_link_the_account_replaced_after_the_poll_bound_it_is_withheld_once() {
    let (mut rig, a) = a_read();
    let first = rig.sequence(A).unwrap();
    let next = Recorder::new();
    next.script.set_rows(vec![row(A, "Studio", "a1")]);
    let replacement = next.link();
    let rechecks = rig.host().rechecks;
    let a_sent = a.script.sent();
    rig.rt.update(|s, _| {
        s.data.quick_sessions.before_pass = Some(Box::new(move |links| {
            links.stand_in(&[("fa", A)], [("fa".to_owned(), Some(replacement))]);
        }));
    });
    rig.frames(1);
    assert_eq!(rig.host().rechecks, rechecks + 1, "one recheck");
    assert!(rig.host().rejected.is_empty(), "withheld, not refused");
    assert_eq!(rig.sequence(A), None);
    assert_eq!(rig.status(1, A), Some(ScopeStatus::Stale));
    rig.until("A over the new link", |_| next.script.lists() == 1);
    rig.settle();
    assert_eq!(rig.host().rechecks, rechecks + 1, "no further recheck");
    assert!(rig.sequence(A).unwrap() > first);
    let sent = next.script.sent();
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert!(sent[0].starts_with("session.watch") && sent[1].starts_with("session.list"));
    assert_eq!(a.script.sent(), a_sent);
}

#[test]
fn a_link_lost_after_the_poll_bound_it_stays_unbound_with_one_recheck() {
    let (mut rig, a) = a_read();
    let rechecks = rig.host().rechecks;
    let a_sent = a.script.sent();
    rig.rt.update(|s, _| {
        s.data.quick_sessions.before_pass = Some(Box::new(move |links| {
            links.stand_in(&[("fa", A)], [("fa".to_owned(), None)]);
        }));
    });
    rig.frames(1);
    assert_eq!(rig.host().rechecks, rechecks + 1);
    rig.settle();
    assert_eq!(rig.host().rechecks, rechecks + 1, "no further recheck");
    assert_eq!(rig.sequence(A), None);
    assert_eq!(a.script.sent(), a_sent, "nothing is asked");
    assert_eq!(rig.status(1, A), Some(ScopeStatus::Stale));
}

#[test]
fn a_link_made_for_one_computer_never_reads_the_computer_its_pairing_names_next() {
    let (mut rig, a) = a_read();
    rig.want_personas(&[A], &[]);
    rig.until("A's persona read", |_| a.script.persona_reads() == 1);
    let a_sent = a.script.sent();
    // The pairing now records computer B, over the link made for A.
    rig.inventory(&[("fa", Some(B))]);
    rig.want_personas(&[A, B], &[A, B]);
    rig.until("A out of scope", |rig| {
        rig.record(A).last() == Some(&Standing::Exit)
    });
    rig.settle();
    assert_eq!(rig.record(B), [Standing::Unavailable]);
    assert!(rig.rows(1, A).is_empty(), "A is no longer held");
    assert!(rig.rows(1, B).is_empty());
    // Not even under a new number of the binding table on the same link.
    rig.link("fa", None);
    rig.frames(2);
    rig.link("fa", Some(&a));
    rig.settle();
    assert_eq!(rig.record(B), [Standing::Unavailable]);
    assert_eq!(a.script.sent(), a_sent, "nothing for B over A's link");
    assert_eq!(a.open_watches(), 0);
    // A fresh link for B's pairing reads B, and only B's own rows count.
    let fresh = Recorder::new();
    fresh.script.set_rows(vec![row(A, "Studio", "a1")]);
    rig.link("fa", Some(&fresh));
    rig.until("B's first page", |rig| {
        fresh.script.lists() == 1
            && rig
                .status(1, B)
                .is_some_and(|s| s != ScopeStatus::NotYetRead)
    });
    rig.settle();
    assert_eq!(rig.record(B), [Standing::Unavailable, Standing::Bound]);
    assert!(
        rig.rows(1, B).is_empty(),
        "a row attributed to A is not B's"
    );
    assert_eq!(rig.status(1, B), Some(ScopeStatus::IncompleteOrFailed));
    assert_eq!(a.script.sent(), a_sent);
}

#[test]
fn a_persona_answer_and_a_deletion_from_a_kept_past_its_pairing_change_never_touch_b() {
    let (mut rig, a) = a_read();
    let choices = |rig: &Rig, id: &str| {
        rig.host()
            .engine
            .persona_choices(&key(id))
            .map(|choices| choices.revision())
    };
    // A's persona answer and a deletion of A's row `a1` (which names no
    // computer) arrive, and are kept back.
    rig.stash();
    rig.want_personas(&[A], &[]);
    rig.until("A's persona answer kept back", |rig| {
        a.script.persona_reads() == 1 && rig.stashed() == 1
    });
    a.notice(&json!({"version": 1, "deleted": ["a1"]}));
    rig.until("A's deletion kept back", |rig| rig.stashed() == 2);
    let late = rig.take_stash();
    assert_eq!(choices(&rig, A), None);
    // The pairing now names B, which gets a fresh link of its own and a
    // row with the same id.
    rig.inventory(&[("fa", Some(B))]);
    rig.until("A out of scope", |rig| {
        rig.record(A).last() == Some(&Standing::Exit)
    });
    let fresh = Recorder::new();
    fresh.script.set_rows(vec![row(B, "Desk", "a1")]);
    rig.link("fa", Some(&fresh));
    rig.want_personas(&[B], &[]);
    rig.until("B's rows and choices", |rig| {
        rig.rows(1, B) == ["a1"] && choices(rig, B).is_some()
    });
    let revision = choices(&rig, B);
    let a_sent = a.script.sent();
    // A's kept answers land now.
    rig.restage(late);
    rig.settle();
    assert_eq!(rig.rows(1, B), ["a1"], "A's deletion left B's row");
    assert_eq!(choices(&rig, B), revision, "A's answer left B's choices");
    assert_eq!(choices(&rig, A), None, "A's answer was not taken");
    assert!(rig.host().engine.row(&row_key(B, "a1")).is_some());
    assert_eq!(a.script.sent(), a_sent);
    assert_eq!(fresh.script.persona_reads(), 1);
}

#[test]
fn the_driver_refuses_an_old_number_or_another_link_and_takes_only_a_higher_one() {
    let (mut rig, a) = a_read();
    let held = rig.host().bindings.clone();
    let [binding] = &held[..] else {
        panic!("one binding: {}", held.len());
    };
    let (sequence, conn) = (binding.generation, binding.conn.clone());
    let other = Recorder::new();
    let results = Arc::new(std::sync::Mutex::new(Vec::new()));
    let seen = results.clone();
    rig.rt.update(move |s, _| {
        let host = &mut s.data.quick_sessions;
        let driver = host.driver.as_mut().unwrap();
        let now = Instant::now();
        let none = BTreeSet::new();
        let bind = |generation, conn: &Conn| Binding {
            owner: key(A),
            generation,
            conn: conn.clone(),
        };
        let mut results = seen.lock().unwrap();
        // The same link under its own number is kept.
        let kept = driver.reconcile(
            &mut host.engine,
            &[bind(sequence, &conn)],
            &none,
            &none,
            now,
        );
        results.push(kept.rejected.clone());
        // Another link under that number is refused, and A is cut off.
        let other = other.conn("fa");
        let refused = driver.reconcile(
            &mut host.engine,
            &[bind(sequence, &other)],
            &none,
            &none,
            now,
        );
        results.push(refused.rejected.clone());
        // The first link back under that number, after the loss: refused.
        let replay = driver.reconcile(
            &mut host.engine,
            &[bind(sequence, &conn)],
            &none,
            &none,
            now,
        );
        results.push(replay.rejected.clone());
        // A higher number connects again.
        let higher = driver.reconcile(
            &mut host.engine,
            &[bind(sequence + 100, &conn)],
            &none,
            &none,
            now,
        );
        results.push(higher.rejected.clone());
    });
    let results = results.lock().unwrap().clone();
    assert_eq!(results, [vec![], vec![key(A)], vec![key(A)], vec![]]);
    drop(a);
}
