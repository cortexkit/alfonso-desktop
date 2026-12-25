use super::through::Reading;
use super::*;

#[test]
fn forgetting_a_shown_transcript_frees_its_watches_and_restarts_without_a_claim() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_time()
        .build()
        .unwrap();
    let [key, other] = ["alfonso:head", "another-chat"].map(|id| ("broca".into(), id.into()));
    let mut all = Transcripts::default();
    let start = |all: &mut Transcripts, session: &Key| {
        assert!(matches!(all.acquire(session, true), Some(None)));
        let task = runtime.spawn(std::future::pending::<()>());
        let (shown, showing) = tokio::sync::watch::channel(false);
        let generation = all.begin_follow(session, Reading::new(task.abort_handle(), shown, None));
        let page = page(fixture_bytes!("phone-reader-simple-v1/01-newest-page.json")).unwrap();
        let claim = Held::from_page(&page);
        assert!(claim.is_some());
        all.apply_update(session, generation, Update::Readable(Readable::Ready));
        all.apply_update(session, generation, Update::Page(page));
        all.apply_update(session, generation, Update::Held(claim));
        while let Some(wakes) = all.begin_wakes(session, Instant::now()) {
            all.apply_wakes(session, &wakes, Ok(Default::default()), Instant::now());
        }
        all.apply_update(session, generation, Update::NoticesListening);
        let held = all.of(session).unwrap();
        assert!(!held.messages.is_empty());
        assert!(held.held.is_some());
        assert_eq!(held.state, State::Live);
        (task, showing, generation)
    };
    let (task, showing, generation) = start(&mut all, &key);
    let (other_task, other_showing, other_generation) = start(&mut all, &other);
    let other_revision = all.of(&other).unwrap().revision();
    assert_eq!(all.held_watches(None), 2 * WATCHES_SHOWN);
    all.forget(&key);

    assert_eq!(
        all.held_watches(None),
        WATCHES_SHOWN,
        "the forgotten transcript still reserves watch slots"
    );
    assert_eq!(all.held_watches(Some(&key)), 2 * WATCHES_SHOWN);
    assert!(all.of(&key).is_none());
    assert_eq!(all.readable_of(&key), None);
    assert!(all.notices_request(&key).is_none());
    assert!(
        showing.has_changed().is_err(),
        "the old display signal is still held"
    );
    runtime.block_on(async {
        assert!(
            tokio::time::timeout(Duration::from_secs(1), task)
                .await
                .unwrap()
                .unwrap_err()
                .is_cancelled()
        );
    });

    assert!(matches!(all.acquire(&key, true), Some(None)));
    all.apply_update(&key, generation, Update::Failed("late answer".into()));
    let fresh = all.of(&key).unwrap();
    assert_eq!(fresh.state, State::Loading);
    assert!(fresh.messages.is_empty() && fresh.held.is_none());
    assert!(fresh.wakes.is_empty() && fresh.notice_records.is_empty());
    assert_eq!(fresh.users, 1);

    assert!(!other_task.is_finished());
    assert!(*other_showing.borrow());
    let untouched = all.of(&other).unwrap();
    assert_eq!(untouched.revision(), other_revision);
    assert_eq!(untouched.generation, other_generation);
    assert_eq!(untouched.users, 1);
    assert!(untouched.follow.is_some());
    assert_eq!(untouched.readable, Readable::Ready);
    assert!(untouched.notices_listening && untouched.held.is_some());
    assert!(!untouched.messages.is_empty());
}

#[test]
fn tool_display_counts_shown_and_kept_follows_before_reserving() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    let mut all = Transcripts::default();
    let key = |i| ("opencode2".into(), format!("s{i}"));
    for i in 0..10 {
        let task = runtime.spawn(std::future::pending::<()>());
        all.by.insert(
            key(i),
            Transcript {
                users: usize::from(i < 6),
                let_go: (i >= 6).then_some(i),
                follow: Reading::held(&task),
                ..Transcript::default()
            },
        );
    }
    all.trim();
    assert_eq!(all.held_watches(None), 6 * 3 + 4);
    assert_eq!(all.held_watches(Some(&key(0))), 22);
    assert_eq!(all.held_watches(Some(&key(6))), 24);
    assert_eq!(all.held_watches(Some(&key(10))), 25);
}
