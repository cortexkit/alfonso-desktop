//! One subscription per computer with windows on it, listed only after its
//! first notice, what that first notice must be, and the 20 second deadline
//! for it.

use super::*;

#[tokio::test(start_paused = true)]
async fn two_windows_on_one_computer_share_one_watch_and_one_list_per_filter() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let all = [rig.acquire(&a(), None), rig.acquire(&a(), None)];
    let project = [rig.acquire(&a(), Some("P")), rig.acquire(&a(), Some("P"))];
    assert_eq!(rig.bind(&bindings), changed());
    settle().await;
    // The subscription goes first; nothing is listed before its first notice.
    assert_eq!(link.sent(), vec![WATCH]);
    assert_eq!(rig.scope(all[0]), Some(ScopeStatus::NotYetRead));
    link.answer(page(&[row(&a(), "Q", "qs_q")], None));
    link.answer(page(&[row(&a(), "P", "qs_p")], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    settle().await;
    assert_eq!(
        link.sent(),
        vec![WATCH.into(), list(None, None), list(Some("P"), None)]
    );
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    for window in all.iter().chain(&project) {
        assert_eq!(rig.scope(*window), Some(ScopeStatus::Complete));
    }
    assert_eq!(rig.ids(all[1]), ["qs_p", "qs_q"]);
    assert_eq!(rig.ids(project[1]), ["qs_p"]);
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent().len(), 3);
    assert!(!stream.is_dropped());
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn two_computers_with_the_same_row_id_keep_their_rows_apart() {
    let mut rig = Rig::new();
    let (link_a, mut bindings) = a_bound();
    let link_b = Link::new();
    bindings.push(bind(b(), 1, &link_b.conn("paired-b")));
    let streams = [link_a.open_watch(), link_b.open_watch()];
    let windows = [rig.acquire(&a(), None), rig.acquire(&b(), None)];
    assert_eq!(rig.bind(&bindings), changed());
    for (link, owner, chat) in [(&link_a, a(), "chat-a"), (&link_b, b(), "chat-b")] {
        let mut row = row(&owner, "P", "qs_same");
        row["session"] = json!(chat);
        link.answer(page(&[row], None));
    }
    for stream in &streams {
        stream.notice(&changes(0, &[]));
    }
    for _ in 0..4 {
        assert!(rig.deliver().await);
    }
    for link in [&link_a, &link_b] {
        assert_eq!(link.sent(), vec![WATCH.into(), list(None, None)]);
    }
    for (window, owner, chat) in [(windows[0], a(), "chat-a"), (windows[1], b(), "chat-b")] {
        assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
        assert_eq!(rig.ids(window), ["qs_same"]);
        let key = RowKey {
            owner: owner.clone(),
            id: "qs_same".into(),
        };
        let row = rig.sessions.row(&key).expect("the computer's own row");
        assert_eq!(row.computer.id, owner.as_str());
        assert_eq!(row.session, chat);
    }
    rig.assert_idle(&[&link_a, &link_b]).await;
    assert_clean(&[&link_a, &link_b]);
}

#[tokio::test(start_paused = true)]
async fn an_empty_first_notice_and_an_empty_list_complete_with_no_rows() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    link.answer(page(&[], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(window), Vec::<String>::new());
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![WATCH.into(), list(None, None)]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn an_unknown_list_operation_is_distinct_from_an_ordinary_failure_or_pending_read() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    assert!(!rig.driver.list_unsupported(&a()));
    link.answer(Answer::Now(Err(PairedError::Refused {
        code: "unknown_method".into(),
        message: "unknown list operation".into(),
        detail: None,
    })));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::IncompleteOrFailed));
    assert!(rig.driver.list_unsupported(&a()));

    let release = link.hold();
    stream.notice(&changes(1, &[]));
    assert!(rig.deliver().await);
    assert!(
        !rig.driver.list_unsupported(&a()),
        "a newer read is pending"
    );
    release.send(refusal()).unwrap();
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::IncompleteOrFailed));
    assert!(
        !rig.driver.list_unsupported(&a()),
        "the generic failure gives no update advice"
    );
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_malformed_first_notice_ends_the_watch_once_and_lists_nothing() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    let sent_at = Instant::now();
    // A version with no list of changes cannot start a subscription.
    stream.raw(br#"{"version":0}"#);
    assert!(rig.deliver().await);
    settle().await;
    // The link still holds the stream open, but the driver let it go.
    assert!(stream.is_dropped());
    assert_eq!(link.sent(), vec![WATCH]);
    assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
    assert_eq!(rig.driver.next_due(), Some(sent_at + secs(1)));
    tokio::time::advance(millis(999)).await;
    assert_eq!(rig.bind(&bindings), Reconciled::default());
    settle().await;
    assert_eq!(link.sent(), vec![WATCH]);
    tokio::time::advance(millis(1)).await;
    let _next = link.open_watch();
    assert_eq!(rig.bind(&bindings), Reconciled::default());
    settle().await;
    assert_eq!(link.sent(), vec![WATCH, WATCH]);
    assert_eq!(rig.driver.next_due(), Some(Instant::now() + secs(20)));
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_malformed_later_frame_keeps_the_watch_reading() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    link.answer(page(&[row(&a(), "P", "qs_1")], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    // The broken frame may hide a change, so the engine lists again.
    link.answer(page(&[row(&a(), "P", "qs_1")], None));
    stream.raw(b"not a notice");
    assert!(rig.deliver().await);
    settle().await;
    assert!(!stream.is_dropped());
    assert_eq!(
        link.sent(),
        vec![WATCH.into(), list(None, None), list(None, None)]
    );
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    // The next frame is still read and applied.
    stream.notice(&json!({ "version": 1, "deleted": ["qs_1"] }));
    assert!(rig.deliver().await);
    assert_eq!(rig.ids(window), Vec::<String>::new());
    assert!(!stream.is_dropped());
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent().len(), 3);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_watch_that_never_opens_is_given_up_at_twenty_seconds() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stall = link.stall_watch();
    let window = rig.acquire(&a(), None);
    let sent_at = Instant::now();
    assert_eq!(rig.bind(&bindings), changed());
    settle().await;
    assert_eq!(link.sent(), vec![WATCH]);
    assert_eq!(rig.driver.next_due(), Some(sent_at + secs(20)));
    tokio::time::advance(secs(20) - millis(1)).await;
    assert_eq!(rig.bind(&bindings), Reconciled::default());
    settle().await;
    assert!(!stall.is_closed());
    // The app reconciles because the deadline passed, and nothing else.
    tokio::time::advance(millis(1)).await;
    assert_eq!(rig.bind(&bindings), changed());
    settle().await;
    assert!(stall.is_closed());
    assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
    assert_eq!(rig.driver.next_due(), Some(sent_at + secs(21)));
    assert_eq!(link.sent(), vec![WATCH]);
    tokio::time::advance(secs(1)).await;
    let _next = link.open_watch();
    assert_eq!(rig.bind(&bindings), Reconciled::default());
    settle().await;
    assert_eq!(link.sent(), vec![WATCH, WATCH]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_watch_that_opens_silent_is_given_up_by_any_event_at_twenty_seconds() {
    let mut rig = Rig::new();
    let (link, mut bindings) = a_bound();
    let stream = link.open_watch();
    rig.acquire(&a(), None);
    // B's persona answer becomes stale when B moves to a new link.
    let link_b = Link::new();
    link_b.answer(starters());
    bindings.push(bind(b(), 1, &link_b.conn("paired-b")));
    let sent_at = Instant::now();
    rig.reconcile(&bindings, &[b()], &[]);
    let stale = rig.event().await;
    bindings[1] = bind(b(), 2, &link_b.conn("paired-b"));
    assert_eq!(rig.bind(&bindings), changed());
    tokio::time::advance(secs(20)).await;
    // The answer itself is ignored, but A's silent watch was given up.
    assert!(rig.handle(stale));
    settle().await;
    assert!(stream.is_dropped());
    assert_eq!(rig.status(&b()), PersonaStatus::NotRequested);
    assert_eq!(rig.driver.next_due(), Some(sent_at + secs(21)));
    assert_eq!(link.sent(), vec![WATCH]);
    assert_eq!(link_b.sent(), vec![READ]);
    assert_clean(&[&link, &link_b]);
}

#[tokio::test(start_paused = true)]
async fn a_watch_quiet_after_its_first_notice_stays_open() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    tokio::time::advance(secs(5)).await;
    link.answer(page(&[], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    assert_eq!(rig.driver.next_due(), None);
    tokio::time::advance(secs(60)).await;
    assert_eq!(rig.bind(&bindings), Reconciled::default());
    settle().await;
    assert!(!stream.is_dropped());
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![WATCH.into(), list(None, None)]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_first_notice_handled_just_before_the_deadline_is_applied_and_listed() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    tokio::time::advance(secs(20) - millis(1)).await;
    link.answer(page(&[row(&a(), "P", "qs_1")], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    settle().await;
    assert_eq!(link.sent(), vec![WATCH.into(), list(None, None)]);
    assert_eq!(rig.driver.next_due(), None);
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(window), ["qs_1"]);
    rig.assert_idle(&[&link]).await;
    assert!(!stream.is_dropped());
    assert_clean(&[&link]);
}

/// A first notice queued in time but handled `late` after the deadline,
/// with no reconcile for the deadline in between, ends the watch once.
async fn first_notice_handled_after_the_deadline(late: Duration) {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    let sent_at = Instant::now();
    rig.bind(&bindings);
    tokio::time::advance(secs(10)).await;
    stream.notice(&changes(0, &[]));
    let queued = rig.event().await;
    tokio::time::advance(secs(10) + late).await;
    assert!(rig.handle(queued));
    settle().await;
    assert!(stream.is_dropped());
    assert_eq!(link.sent(), vec![WATCH]);
    assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
    let ended_at = sent_at + secs(20) + late;
    assert_eq!(rig.driver.next_due(), Some(ended_at + secs(1)));
    // The ignored notice was no second end: the next end waits two seconds,
    // not four.
    tokio::time::advance(secs(1)).await;
    let next = link.open_watch();
    rig.bind(&bindings);
    settle().await;
    assert_eq!(link.sent(), vec![WATCH, WATCH]);
    next.refuse();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(2));
    assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_first_notice_handled_at_the_deadline_ends_the_watch_once() {
    first_notice_handled_after_the_deadline(Duration::ZERO).await;
}

#[tokio::test(start_paused = true)]
async fn a_first_notice_handled_past_the_deadline_ends_the_watch_once() {
    first_notice_handled_after_the_deadline(secs(5)).await;
}
