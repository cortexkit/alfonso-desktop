//! List pages: sent as soon as the engine offers them, continued by the
//! answers alone, and dropped or repeated exactly as the engine decides.

use super::*;
use crate::quick_sessions::{Retired, RetirementCause};

/// The recorded first page, for project `proj_example` two rows at a time.
fn first_page() -> String {
    list_request(2, Some("proj_example"), None)
}

/// The recorded final page, continued from the first.
fn final_page() -> String {
    list_request(2, Some("proj_example"), Some(RECORDED_CURSOR))
}

/// The recorded computer on a fresh link under 1, with one window on the
/// recorded project, its subscription started and its first page sent.
async fn recorded_rig(first: Answer) -> (Rig, Arc<Link>, Vec<Binding>, Stream, ConsumerId) {
    let mut rig = Rig::with_limit(2);
    let link = Link::new();
    let bindings = vec![bind(recorded(), 1, &link.conn("paired-example"))];
    let stream = link.open_watch();
    let window = rig.acquire(&recorded(), Some("proj_example"));
    rig.bind(&bindings);
    link.answer(first);
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    settle().await;
    assert_eq!(link.sent(), vec![WATCH.into(), first_page()]);
    (rig, link, bindings, stream, window)
}

#[tokio::test(start_paused = true)]
async fn each_answer_sends_its_exact_continuation_without_a_reconcile() {
    let (mut rig, link, _bindings, _stream, window) =
        recorded_rig(recorded_page("list.json")).await;
    link.answer(recorded_page("list-final-page.json"));
    assert!(rig.deliver().await);
    settle().await;
    assert_eq!(link.sent(), vec![WATCH.into(), first_page(), final_page()]);
    assert_eq!(rig.scope(window), Some(ScopeStatus::NotYetRead));
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(window), ["qs_chat", "qs_code", "qs_code_web"]);
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent().len(), 3);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_row_deleted_while_paging_is_retired_and_the_paging_completes() {
    let (mut rig, link, _bindings, stream, window) = recorded_rig(recorded_page("list.json")).await;
    let release = link.hold();
    assert!(rig.deliver().await);
    stream.notice(&json!({ "version": 1, "deleted": ["qs_code"] }));
    assert!(rig.deliver().await);
    settle().await;
    assert_eq!(link.sent(), vec![WATCH.into(), first_page(), final_page()]);
    assert_eq!(
        rig.sessions.take_retired(),
        vec![Retired {
            key: RowKey {
                owner: recorded(),
                id: "qs_code".into(),
            },
            cause: RetirementCause::WatchDeletion,
        }]
    );
    let final_reply = &recording("quick-sessions-v1.3", "list-final-page.json")["reply"];
    release
        .send(Ok(serde_json::to_vec(final_reply).unwrap()))
        .unwrap();
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(window), ["qs_chat", "qs_code_web"]);
    assert_eq!(rig.sessions.take_retired(), Vec::<Retired>::new());
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent().len(), 3);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn skipped_versions_while_paging_mark_it_incomplete_and_list_again() {
    let (mut rig, link, _bindings, stream, window) = recorded_rig(recorded_page("list.json")).await;
    let release = link.hold();
    assert!(rig.deliver().await);
    // Version 1 never arrived: a change may have been missed.
    stream.notice(&changes(2, &[]));
    assert!(rig.deliver().await);
    settle().await;
    assert_eq!(link.sent(), vec![WATCH.into(), first_page(), final_page()]);
    let final_reply = &recording("quick-sessions-v1.3", "list-final-page.json")["reply"];
    release
        .send(Ok(serde_json::to_vec(final_reply).unwrap()))
        .unwrap();
    link.answer(recorded_page("list-final-page.json"));
    assert!(rig.deliver().await);
    settle().await;
    assert_eq!(rig.scope(window), Some(ScopeStatus::IncompleteOrFailed));
    assert_eq!(rig.ids(window), ["qs_chat", "qs_code", "qs_code_web"]);
    assert_eq!(
        link.sent(),
        vec![WATCH.into(), first_page(), final_page(), first_page()]
    );
    // The clean list that follows proves the other two rows gone.
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(window), ["qs_chat"]);
    let retired: Vec<_> = rig
        .sessions
        .take_retired()
        .into_iter()
        .map(|retired| (retired.key.id, retired.cause))
        .collect();
    assert_eq!(
        retired,
        [
            ("qs_code".to_owned(), RetirementCause::ConfirmedAbsence),
            ("qs_code_web".to_owned(), RetirementCause::ConfirmedAbsence),
        ]
    );
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent().len(), 4);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_link_lost_between_pages_sends_no_continuation_and_keeps_the_rows() {
    let (mut rig, link, _bindings, stream, window) =
        recorded_rig(recorded_page("list-final-page.json")).await;
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    link.answer(recorded_page("list.json"));
    stream.notice(&changes(1, &["qs_code"]));
    assert!(rig.deliver().await);
    let first_answer = rig.event().await;
    assert_eq!(link.sent(), vec![WATCH.into(), first_page(), first_page()]);
    // The link goes away before its answer is handled.
    assert_eq!(rig.bind(&[]), changed());
    settle().await;
    assert!(stream.is_dropped());
    assert!(!rig.handle(first_answer));
    settle().await;
    assert_eq!(rig.scope(window), Some(ScopeStatus::Stale));
    assert_eq!(rig.ids(window), ["qs_chat"]);
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent().len(), 3);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_notice_from_a_released_watch_is_ignored() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    link.answer(page(&[], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    stream.notice(&changes(1, &["qs_1"]));
    let queued = rig.event().await;
    rig.sessions.release(window);
    assert_eq!(rig.bind(&bindings), Reconciled::default());
    settle().await;
    assert!(stream.is_dropped());
    assert!(!rig.handle(queued));
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![WATCH.into(), list(None, None)]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn rows_naming_another_computer_are_not_applied() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    let foreign = row(&b(), "P", "qs_foreign");
    link.answer(page(&[foreign, row(&a(), "P", "qs_own")], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::IncompleteOrFailed));
    assert_eq!(rig.ids(window), ["qs_own"]);
    for owner in [a(), b()] {
        let key = RowKey {
            owner,
            id: "qs_foreign".into(),
        };
        assert!(rig.sessions.row(&key).is_none());
    }
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), vec![WATCH.into(), list(None, None)]);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_failed_page_waits_for_a_notice_while_another_project_keeps_paging() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let p = rig.acquire(&a(), Some("P"));
    let q = rig.acquire(&a(), Some("Q"));
    rig.bind(&bindings);
    link.answer(Answer::Now(refusal()));
    link.answer(page(&[row(&a(), "Q", "qs_q1")], Some("q-next")));
    link.answer(page(&[row(&a(), "Q", "qs_q2")], None));
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    for _ in 0..3 {
        assert!(rig.deliver().await);
    }
    assert_eq!(rig.scope(p), Some(ScopeStatus::IncompleteOrFailed));
    assert_eq!(rig.scope(q), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(q), ["qs_q1", "qs_q2"]);
    let paged = vec![
        WATCH.into(),
        list(Some("P"), None),
        list(Some("Q"), None),
        list(Some("Q"), Some("q-next")),
    ];
    assert_eq!(link.sent(), paged);
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent(), paged);
    // Only a later notice lists the failed project again.
    link.answer(page(&[row(&a(), "P", "qs_p1")], None));
    link.answer(page(&[row(&a(), "Q", "qs_q1")], None));
    stream.notice(&changes(1, &["qs_p1"]));
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(p), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(p), ["qs_p1"]);
    let mut relisted = paged;
    relisted.extend([list(Some("P"), None), list(Some("Q"), None)]);
    assert_eq!(link.sent(), relisted);
    assert_clean(&[&link]);
}

#[tokio::test(start_paused = true)]
async fn a_broken_notice_during_a_failing_list_sends_one_follow_up_at_once() {
    let mut rig = Rig::new();
    let (link, bindings) = a_bound();
    let stream = link.open_watch();
    let window = rig.acquire(&a(), None);
    rig.bind(&bindings);
    let release = link.hold();
    stream.notice(&changes(0, &[]));
    assert!(rig.deliver().await);
    stream.raw(b"not a notice");
    assert!(rig.deliver().await);
    settle().await;
    // The page on its way is not repeated while it is still running.
    assert_eq!(link.sent(), vec![WATCH.into(), list(None, None)]);
    link.answer(page(&[row(&a(), "P", "qs_1")], None));
    release.send(refusal()).unwrap();
    assert!(rig.deliver().await);
    settle().await;
    assert_eq!(rig.scope(window), Some(ScopeStatus::IncompleteOrFailed));
    assert_eq!(
        link.sent(),
        vec![WATCH.into(), list(None, None), list(None, None)]
    );
    assert!(rig.deliver().await);
    assert_eq!(rig.scope(window), Some(ScopeStatus::Complete));
    assert_eq!(rig.ids(window), ["qs_1"]);
    rig.assert_idle(&[&link]).await;
    assert_eq!(link.sent().len(), 3);
    assert_clean(&[&link]);
}
