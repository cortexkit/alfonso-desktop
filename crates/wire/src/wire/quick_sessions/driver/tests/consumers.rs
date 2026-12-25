//! Windows coming and going while their computers' reads run: a window that
//! lets go stops only the work nothing else needs, and answers that arrive
//! for work given up, or for a link since replaced, change nothing.

use super::*;

#[tokio::test(start_paused = true)]
async fn the_last_window_on_a_computer_stops_its_watch_and_spares_every_other_reader() {
    let mut rig = Rig::new();
    let (link_a, mut bindings) = a_bound();
    let link_b = Link::new();
    bindings.push(bind(b(), 1, &link_b.conn("paired-b")));
    let stream_a = link_a.open_watch();
    let stream_b = link_b.open_watch();
    // A's persona read stays on its way while A's windows come and go.
    let read_a = link_a.hold();
    let on_a = [rig.acquire(&a(), None), rig.acquire(&a(), None)];
    let on_b = rig.acquire(&b(), None);
    assert_eq!(rig.reconcile(&bindings, &[a()], &[]), changed());
    settle().await;
    assert_eq!(link_a.sent(), vec![WATCH, READ]);
    assert_eq!(link_b.sent(), vec![WATCH]);
    link_a.answer(page(&[row(&a(), "P", "qs_a")], None));
    link_b.answer(page(&[row(&b(), "P", "qs_b")], None));
    stream_a.notice(&changes(0, &[]));
    stream_b.notice(&changes(0, &[]));
    for _ in 0..4 {
        assert!(rig.deliver().await);
    }
    assert_eq!(rig.scope(on_a[1]), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(on_a[1]), ["qs_a"]);
    assert_eq!(rig.scope(on_b), Some(ScopeStatus::Complete));
    // One of A's two windows closes: the other still shows the same list.
    rig.sessions.release(on_a[0]);
    assert_eq!(rig.reconcile(&bindings, &[a()], &[]), Reconciled::default());
    settle().await;
    assert!(!stream_a.is_dropped());
    assert_eq!(rig.scope(on_a[1]), Some(ScopeStatus::Complete));
    // The last one closes: A's watch stops, and nothing else does.
    rig.sessions.release(on_a[1]);
    assert_eq!(rig.reconcile(&bindings, &[a()], &[]), Reconciled::default());
    settle().await;
    assert!(stream_a.is_dropped());
    assert!(!stream_b.is_dropped());
    assert!(!read_a.is_closed());
    assert_eq!(rig.scope(on_a[1]), None);
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    assert_eq!(rig.driver.next_due(), None);
    // A's persona read still answers and applies.
    read_a.send(Ok(recorded_reply("read-stored.json"))).unwrap();
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert_eq!(rig.first_slot(&a()), "@example/session-custom");
    // B's watch still reads changes and lists them.
    link_b.answer(page(
        &[row(&b(), "P", "qs_b"), row(&b(), "P", "qs_b2")],
        None,
    ));
    stream_b.notice(&changes(1, &["qs_b2"]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(on_b), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(on_b), ["qs_b", "qs_b2"]);
    rig.assert_idle(&[&link_a, &link_b]).await;
    assert_eq!(
        link_a.sent(),
        vec![WATCH.into(), READ.into(), list(None, None)]
    );
    assert_eq!(
        link_b.sent(),
        vec![WATCH.into(), list(None, None), list(None, None)]
    );
    assert_clean(&[&link_a, &link_b]);
}

#[tokio::test(start_paused = true)]
async fn a_page_answering_after_its_window_closed_is_dropped_and_not_continued() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let p = rig.acquire(&a(), Some("P"));
    let q = rig.acquire(&a(), Some("Q"));
    rig.bind(&bindings);
    // The engine offers project P's page first.
    let page_p = link.hold();
    link.answer(page(&[row(&a(), "Q", "qs_q")], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    let sent = vec![WATCH.into(), list(Some("P"), None), list(Some("Q"), None)];
    assert_eq!(link.sent(), sent);
    assert_eq!(rig.scope(q), Some(ScopeStatus::Complete));
    assert_eq!(rig.scope(p), Some(ScopeStatus::NotYetRead));
    // P's window closes while its page is on its way. Q still holds the
    // watch, so the page is left to finish.
    rig.sessions.release(p);
    assert_eq!(rig.bind(&bindings), Reconciled::default());
    settle().await;
    assert!(!stream.is_dropped());
    assert!(!page_p.is_closed());
    // The page answers with a row and a continuation; neither is used.
    page_p
        .send(Ok(page_body(&[row(&a(), "P", "qs_p")], Some("p-next"))))
        .unwrap();
    assert!(!rig.deliver().await);
    settle().await;
    assert_eq!(link.sent(), sent);
    let dropped = RowKey {
        owner: a(),
        id: "qs_p".into(),
    };
    assert!(rig.sessions.row(&dropped).is_none());
    assert_eq!(rig.scope(p), None);
    assert_eq!(rig.scope(q), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(q), ["qs_q"]);
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), sent);
    assert!(!stream.is_dropped());
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn answers_from_before_a_new_number_on_the_same_link_change_nothing() {
    let mut rig = Rig::new();
    let link = Link::new();
    // The app renumbers the link without it changing: the same connection
    // under a higher sequence number.
    let conn = link.conn("paired-a");
    let first = link.open_watch();
    link.answer(starters());
    let window = rig.acquire(&a(), None);
    assert_eq!(
        rig.reconcile(&[bind(a(), 1, &conn)], &[a()], &[]),
        changed()
    );
    // Every kind of answer the first number's tasks can queue: a persona
    // read, a list page, a later notice and the watch's end.
    let late_read = rig.event().await;
    link.answer(page(&[row(&a(), "P", "qs_old")], None));
    first.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    let late_page = rig.event().await;
    first.notice(&changes(1, &["qs_late"]));
    let late_notice = rig.event().await;
    first.close();
    let late_end = rig.event().await;
    assert_eq!(rig.status(&a()), PersonaStatus::Reading);
    assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
    let second = link.open_watch();
    link.answer(stored());
    let renumbered = [bind(a(), 2, &conn)];
    assert_eq!(rig.reconcile(&renumbered, &[a()], &[]), changed());
    settle().await;
    let sent = vec![
        WATCH.into(),
        READ.into(),
        list(None, None),
        WATCH.into(),
        READ.into(),
    ];
    assert_eq!(link.sent(), sent);
    let opening = rig.driver.next_due();
    assert_eq!(opening, Some(Instant::now() + secs(20)));
    for late in [late_read, late_page, late_notice, late_end] {
        assert!(!rig.handle(late));
        settle().await;
        assert_eq!(rig.status(&a()), PersonaStatus::Reading);
        assert!(rig.choices(&a()).is_none());
        assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
        assert_eq!(rig.ids(window), Vec::<String>::new());
        assert_eq!(rig.driver.next_due(), opening);
        assert!(!second.is_dropped());
        assert_eq!(link.sent(), sent);
    }
    for id in ["qs_old", "qs_late"] {
        let key = RowKey {
            owner: a(),
            id: id.into(),
        };
        assert!(rig.sessions.row(&key).is_none());
    }
    // The second number's own tasks carry on as if nothing came late.
    assert!(rig.deliver().await);
    assert_eq!(rig.status(&a()), PersonaStatus::Ready);
    assert_eq!(rig.first_slot(&a()), "@example/session-custom");
    link.answer(page(&[row(&a(), "P", "qs_new")], None));
    second.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(window), ["qs_new"]);
    rig.assert_idle(&[&link]).await;
    let mut listed = sent;
    listed.push(list(None, None));
    assert_eq!(link.sent(), listed);
    assert_clean(&[&link]);
}
