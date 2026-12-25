//! How long a computer's next subscription waits after its watch ends, and
//! what starts the waits over.

use super::*;

/// Wait out the pause after the last end, then send the next subscription
/// on a fresh stream.
async fn resubscribe(rig: &mut Rig, link: &Link, bindings: &[Binding]) -> Stream {
    tokio::time::advance(rig.pause()).await;
    let stream = link.open_watch();
    assert_eq!(rig.bind(bindings), Reconciled::default());
    settle().await;
    stream
}

/// Deliver the first notice of `stream` and the list page it calls for.
async fn start(rig: &mut Rig, link: &Link, stream: &Stream) {
    link.answer(page(&[], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
}

#[tokio::test(start_paused = true)]
async fn clean_closes_after_the_first_notice_wait_longer_up_to_a_minute() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let mut stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    settle().await;
    let mut sent = vec![WATCH.to_owned()];
    for wait in [1, 2, 4, 8, 16, 32, 60, 60] {
        start(&mut rig, &link, &stream).await;
        stream.close();
        assert!(rig.deliver().await);
        let ended_at = Instant::now();
        sent.push(list(None, None));
        assert_eq!(link.sent(), sent);
        assert_eq!(rig.scope(window), Some(ScopeStatus::Stale));
        assert_eq!(rig.driver.next_due(), Some(ended_at + secs(wait)));
        tokio::time::advance(secs(wait) - millis(1)).await;
        assert_eq!(rig.bind(&bindings), Reconciled::default());
        settle().await;
        assert_eq!(link.sent(), sent);
        tokio::time::advance(millis(1)).await;
        stream = link.open_watch();
        assert_eq!(rig.bind(&bindings), Reconciled::default());
        settle().await;
        sent.push(WATCH.into());
        assert_eq!(link.sent(), sent);
    }
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_refusal_after_the_first_notice_and_a_failed_open_each_count_as_an_end() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    link.answer(page(&[row(&a(), "P", "qs_1")], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    stream.refuse();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(1));
    // The rows stay in sight, marked as no longer current.
    assert_eq!(rig.scope(window), Some(ScopeStatus::Stale));
    assert_eq!(rig.ids(window), ["qs_1"]);
    tokio::time::advance(secs(1)).await;
    link.fail_watch();
    rig.bind(&bindings);
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(2));
    assert_eq!(
        link.sent(),
        vec![WATCH.into(), list(None, None), WATCH.into()]
    );
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_reacquire_during_the_pause_subscribes_when_the_pause_ends() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    stream.refuse();
    assert!(rig.deliver().await);
    let due = Instant::now() + secs(1);
    assert_eq!(rig.driver.next_due(), Some(due));
    // With no window left there is nothing to subscribe for, so nothing is due.
    rig.sessions.release(window);
    assert_eq!(rig.bind(&bindings), Reconciled::default());
    assert_eq!(rig.driver.next_due(), None);
    tokio::time::advance(millis(400)).await;
    let window = rig.acquire(&a(), None);
    assert_eq!(rig.bind(&bindings), Reconciled::default());
    settle().await;
    assert_eq!(link.sent(), vec![WATCH]);
    assert_eq!(rig.driver.next_due(), Some(due));
    tokio::time::advance(millis(599)).await;
    rig.bind(&bindings);
    settle().await;
    assert_eq!(link.sent(), vec![WATCH]);
    tokio::time::advance(millis(1)).await;
    let _next = link.open_watch();
    rig.bind(&bindings);
    settle().await;
    assert_eq!(link.sent(), vec![WATCH, WATCH]);
    assert_eq!(rig.driver.next_due(), Some(due + secs(20)));
    assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_changed_or_deleted_row_starts_the_waits_over_but_skipped_versions_do_not() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    rig.acquire(&a(), None);
    rig.bind(&bindings);
    stream.refuse();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(1));
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    stream.refuse();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(2));
    // Skipped versions with nothing named are no change.
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    start(&mut rig, &link, &stream).await;
    link.answer(page(&[], None));
    stream.notice(&changes(5, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    stream.close();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(4));
    // A changed row is.
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    start(&mut rig, &link, &stream).await;
    link.answer(page(&[row(&a(), "P", "qs_1")], None));
    stream.notice(&changes(1, &["qs_1"]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    stream.close();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(1));
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    stream.refuse();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(2));
    // So is a deleted one.
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    start(&mut rig, &link, &stream).await;
    stream.notice(&json!({ "version": 1, "deleted": ["qs_1"] }));
    assert!(rig.deliver().await);
    stream.close();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(1));
    // Six subscriptions, and a list for each first notice and each change.
    let lists = link
        .sent()
        .iter()
        .filter(|sent| **sent == list(None, None))
        .count();
    assert_eq!((link.sent().len(), lists), (11, 5));
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_watch_that_lasts_a_minute_after_its_first_notice_starts_the_waits_over() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    rig.acquire(&a(), None);
    rig.bind(&bindings);
    stream.refuse();
    assert!(rig.deliver().await);
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    stream.refuse();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(2));
    // A second short of a minute is not long enough.
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    start(&mut rig, &link, &stream).await;
    tokio::time::advance(secs(59)).await;
    stream.close();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(4));
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    start(&mut rig, &link, &stream).await;
    tokio::time::advance(secs(60)).await;
    stream.close();
    assert!(rig.deliver().await);
    assert_eq!(rig.pause(), secs(1));
    assert_clean(&[&link]);
}

/// How the queued event says its subscription ended.
fn end_of(event: &Event) -> End {
    match &event.0 {
        Kind::Ended { end, .. } => *end,
        _ => panic!("not the end of a subscription"),
    }
}

/// Handle the next queued event, which must end a subscription the way
/// `expected` says, and return the log lines handling it wrote.
async fn handle_end(rig: &mut Rig, expected: End) -> Vec<String> {
    let event = rig.event().await;
    assert_eq!(end_of(&event), expected);
    crate::log::capture(|| assert!(rig.handle(event)))
}

/// The one fixed line a refused or unopened subscription logs.
const REFUSAL_LINE: &str = "quick sessions: a computer's session watch was refused or could not \
                            open; subscribing again after a pause";

fn assert_one_refusal_line(lines: &[String]) {
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].ends_with(&format!("{REFUSAL_LINE}\n")),
        "{lines:?}"
    );
    // Neither the computer nor the refusal's own words reach the log.
    for private in ["computer-a", "paired-a", "unavailable", "provider prose"] {
        assert!(!lines[0].contains(private), "{lines:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_refused_or_unopened_watch_logs_one_fixed_line_and_a_clean_close_none() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    start(&mut rig, &link, &stream).await;
    stream.close();
    assert_eq!(handle_end(&mut rig, End::Clean).await, Vec::<String>::new());
    assert_eq!(rig.pause(), secs(1));
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    start(&mut rig, &link, &stream).await;
    stream.refuse();
    assert_one_refusal_line(&handle_end(&mut rig, End::Refused).await);
    assert_eq!(rig.pause(), secs(2));
    tokio::time::advance(rig.pause()).await;
    link.fail_watch();
    rig.bind(&bindings);
    assert_one_refusal_line(&handle_end(&mut rig, End::Refused).await);
    assert_eq!(rig.pause(), secs(4));
    // A refusal queued for a subscription given up since is neither
    // counted nor logged.
    let stream = resubscribe(&mut rig, &link, &bindings).await;
    stream.refuse();
    let queued = rig.event().await;
    assert_eq!(end_of(&queued), End::Refused);
    rig.sessions.release(window);
    rig.bind(&bindings);
    let lines = crate::log::capture(|| assert!(!rig.handle(queued)));
    assert_eq!(lines, Vec::<String>::new());
    assert_eq!(rig.driver.next_due(), None);
    assert_clean(&[&link]);
}
