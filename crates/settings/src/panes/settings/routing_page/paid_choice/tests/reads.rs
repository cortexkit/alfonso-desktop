//! How often the page is read while nobody waits for it.

use super::*;

/// The page again after `asked`, or that nothing is read.
fn reads_page(rig: &mut Rig) -> bool {
    let read = rig.poll().iter().find_map(|request| match request {
        Request::Page { id, .. } => Some(*id),
        _ => None,
    });
    if let Some(id) = read {
        assert!(rig.page(id, Ok(page("open"))));
    }
    read.is_some()
}

/// The ids read after a notice of the vault, answered with `ids`.
fn notice(rig: &mut Rig, ids: &[&str]) {
    rig.question.keys_changed();
    let requests = rig.poll();
    let [Request::Keys { id }] = requests[..] else {
        panic!("only the vault's list is read: {requests:?}");
    };
    assert!(rig.keys(id, ids));
}

#[test]
fn a_notice_of_the_vault_reads_the_page_only_when_an_entry_came_or_went() {
    let mut rig = Rig::on(page("open"));
    for (at, ids, reads) in [
        (20., &["one"][..], false),
        (40., &["one", "two"], true),
        (60., &["two", "one"], false),
        // As many as before, and another one.
        (80., &["one", "three"], true),
        (100., &["one"], true),
    ] {
        rig.clock = at;
        notice(&mut rig, ids);
        assert_eq!(reads_page(&mut rig), reads, "{ids:?}");
        assert!(!reads_page(&mut rig), "once");
    }
}

#[test]
fn reads_nobody_waits_for_are_ten_seconds_apart() {
    let mut rig = Rig::on(page("open"));
    rig.clock = 4.;
    rig.question.read_again();
    let turn = rig.turn();
    assert_eq!(turn.requests, []);
    assert_eq!(turn.wake, Some(Duration::from_secs(6)));
    rig.clock = 10.;
    assert!(reads_page(&mut rig));
    assert_eq!(rig.turn().wake, None, "nothing wakes a window at rest");
}

#[test]
fn a_failed_read_is_made_again_a_few_times_and_keeps_what_was_read() {
    let mut rig = Rig::on(page("open"));
    rig.question.read_again();
    for round in 1..=4 {
        rig.clock = 10. * round as f32;
        let id = rig.read();
        assert!(rig.page(id, Err(Failure::Unreachable)));
        assert!(rig.question.open(PLAN));
    }
    rig.clock = 50.;
    assert_eq!(rig.turn(), Turn::default());
}

#[test]
fn without_routings_page_nothing_is_read_and_nothing_is_asked() {
    let mut question = Question::default();
    let now = Instant::now();
    let link = question.link;
    question.keys_changed();
    question.read_again();
    assert_eq!(question.poll(now, true, link, Some(false)), Turn::default());

    // It stops serving the page: the question goes with it.
    let mut rig = Rig::on(page("open"));
    let now = rig.now();
    let turn = rig.question.poll(now, true, link, Some(false));
    assert!(turn.changed);
    assert!(!rig.question.open(PLAN));
}
