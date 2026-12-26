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

/// The open page once routing knows the key, but none of its models yet: it
/// asks nothing then.
fn without_models() -> Page {
    let mut reply = reply("open");
    reply["models"] = json!([]);
    reply.as_object_mut().unwrap().remove("paid_choice");
    decoded(&reply)
}

/// Lets the page be read whenever it is due from `from` to `until` seconds,
/// answered with `reply`, and says when that was.
fn read_at(rig: &mut Rig, from: u32, until: u32, reply: impl Fn() -> Page) -> Vec<u32> {
    let mut times = Vec::new();
    for second in from..until {
        rig.clock = second as f32;
        for request in rig.poll() {
            let Request::Page { id, .. } = request else {
                panic!("only the page is read: {request:?}");
            };
            assert!(rig.page(id, Ok(reply())));
            times.push(second);
        }
    }
    times
}

#[test]
fn a_new_key_is_asked_about_once_routing_knows_its_models() {
    let mut rig = Rig::on(without_models());
    rig.clock = 60.;
    rig.save_key();
    // The dialog's three reads, and then ever fewer.
    let read = read_at(&mut rig, 60, 100, without_models);
    assert_eq!(read, [60, 61, 63, 73, 93]);
    assert!(!rig.question.open(PLAN));
    assert_eq!(rig.turn().wake, Some(Duration::from_secs(34)));

    assert_eq!(read_at(&mut rig, 100, 1_000, || page("open")), [133]);
    assert!(rig.question.open(PLAN), "the notice shows now");
    assert_eq!(rig.turn(), Turn::default(), "and nothing is read for it");
}

#[test]
fn a_key_that_came_without_this_app_is_asked_about_as_well() {
    let mut rig = Rig::on(without_models());
    rig.clock = 60.;
    notice(&mut rig, &["one", "two"]);
    assert_eq!(read_at(&mut rig, 60, 100, without_models), [60, 70, 90]);
    assert_eq!(read_at(&mut rig, 100, 1_000, || page("open")), [130]);
    assert!(rig.question.open(PLAN));
}

#[test]
fn a_key_that_runs_no_models_isnt_asked_about_for_ever() {
    let mut rig = Rig::on(without_models());
    rig.clock = 60.;
    notice(&mut rig, &["one", "two"]);
    let read = read_at(&mut rig, 60, 5_000, without_models);
    assert_eq!(read, [60, 70, 90, 130, 210, 370, 670]);
    assert_eq!(rig.turn(), Turn::default());
}

#[test]
fn the_page_is_read_again_until_routing_has_its_list_of_models() {
    let not_ready = || {
        let mut reply = reply("open");
        reply["catalog"]["state"] = json!("not_loaded");
        reply.as_object_mut().unwrap().remove("paid_choice");
        decoded(&reply)
    };
    let mut rig = Rig::on(not_ready());
    assert_eq!(read_at(&mut rig, 0, 40, not_ready), [10, 30]);
    assert_eq!(read_at(&mut rig, 40, 1_000, || page("open")), [70]);
    assert!(rig.question.open(PLAN));
}
