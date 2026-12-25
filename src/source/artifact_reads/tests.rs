use std::collections::HashSet;

use alfonso_core::wire::artifacts::{Fetch, Page, REREAD, Scope};
use alfonso_core::wire::{Link, SnapshotEvent};

use super::*;

#[test]
fn a_replaced_link_cannot_finish_the_new_links_first_artifacts_read() {
    let mut data = Data::new(Link::Connecting);
    let computer = "paired-computer";
    let key = Scope::default().key();
    let start = |data: &mut Data| {
        data.scene_paired(computer);
        let binding = data.computer_bindings.get(computer).unwrap().number;
        // A new connection gets a fresh store, so its first ticket can be
        // the same as the last connection's. Only the binding differs.
        let stores = Shown::quiet(&mut data.remote_artifacts);
        stores.remove(computer);
        let lists = stores.entry(computer.into()).or_default();
        lists.place_demand(&HashSet::from([key.clone()]));
        (binding, lists.place_starts().remove(0))
    };
    let (old, first) = start(&mut data);
    let (current, second) = start(&mut data);
    assert_ne!(old, current);
    assert_eq!(first.ticket, second.ticket);
    assert!(!data.take_place_read_there(
        computer,
        old,
        &key,
        (first.ticket, true),
        Err("late".into())
    ));
    assert_eq!(
        data.remote_artifacts[computer].place_reads(),
        1,
        "old reply consumed the replacement's ticket"
    );
    assert!(data.take_place_read_there(
        computer,
        current,
        &key,
        (second.ticket, true),
        Ok(Page::default())
    ));
    assert_eq!(data.remote_artifacts[computer].place_reads(), 0);
    assert!(!data.remote_artifacts[computer].reading(&key));
}

#[test]
fn a_place_read_in_the_arrival_queue_still_belongs_to_the_old_visit() {
    let mut data = Data::new(Link::Connecting);
    let key = Scope::default().key();
    let mut queue = data.artifacts.receiver(&key).unwrap();
    let shown = HashSet::from([key.clone()]);
    let lists = Shown::quiet(&mut data.artifacts);
    lists.place_demand(&shown);
    let old = lists.place_starts().remove(0);
    let answers = data.artifacts.place_answers(&key).unwrap();
    assert!(answers.send(old.ticket, Err("old read".into())));
    // The local path has two deliveries: the answer first reaches the
    // per-list queue. The window leaves and returns before applying it.
    let queued = queue.try_recv().unwrap();
    let lists = Shown::quiet(&mut data.artifacts);
    lists.place_demand(&HashSet::new());
    lists.place_demand(&shown);
    let again = lists.place_starts();
    assert_eq!(
        again.len(),
        1,
        "the new visit waited for a queued answer from the old visit"
    );
    assert_ne!(again[0].ticket, old.ticket);
    data.apply_artifact_event(&key, queued, &[]);
    assert!(
        data.artifacts.reading(&key),
        "the old error ended the new read"
    );
    assert!(answers.send(again[0].ticket, Ok(Page::default())));
    data.apply_artifact_event(&key, queue.try_recv().unwrap(), &[]);
    assert!(!data.artifacts.reading(&key));
}

#[test]
fn a_shown_artifact_list_is_asked_once_until_core_says_it_is_due() {
    let mut data = Data::new(Link::Connecting);
    let shown = HashSet::from(["agent".into()]);
    let hidden = HashSet::new();
    assert!(due(&data, &hidden).is_empty());
    let reads = due(&data, &shown);
    assert!(matches!(reads.as_slice(), [(agent, Fetch::Fresh(1))] if agent == "agent"));
    let (agent, fetch) = reads.into_iter().next().unwrap();
    data.artifacts.begin(&agent, &fetch);
    assert!(
        due(&data, &shown).is_empty(),
        "an in-flight artifacts read was requested again"
    );
    data.artifacts
        .apply_page(&agent, true, Ok(Page::default()), &[]);
    assert!(due(&data, &shown).is_empty(), "asked again before due");

    // Core's read clock is std::time::Instant, not the Tokio clock.
    std::thread::sleep(REREAD);
    assert!(due(&data, &hidden).is_empty());
    assert!(matches!(
        due(&data, &shown).as_slice(),
        [(_, Fetch::Fresh(1))]
    ));
}

/// What a read of a place list answers after its list left sight, and came
/// back and was asked again, reaches the list's arrival queue but never
/// enters the list; what the new read answers does, once.
#[test]
fn a_place_reads_answer_after_its_list_left_sight_never_enters_the_list() {
    let mut data = Data::new(Link::Connecting);
    let key = Scope {
        project: Some("p".into()),
        ..Scope::default()
    }
    .key();
    let mut queue = data.artifacts.receiver(&key).expect("one queue");
    let shown = HashSet::from([key.clone()]);
    let lists = Shown::quiet(&mut data.artifacts);
    lists.place_demand(&shown);
    let old = lists.place_starts().remove(0);
    assert_eq!(lists.place_demand(&HashSet::new()), [old.ticket]);
    lists.place_demand(&shown);
    let new = lists.place_starts().remove(0);
    assert_eq!((&new.key, &new.fetch), (&key, &Fetch::Fresh(1)));
    let answers = data.artifacts.place_answers(&key).expect("its queue");
    let mut land = |data: &mut Data, ticket, result| {
        assert!(answers.send(ticket, result));
        let event = queue.try_recv().expect("the answer is queued");
        assert!(matches!(event, SnapshotEvent::Read(_)));
        data.apply_artifact_event(&key, event, &[]);
    };

    land(&mut data, old.ticket, Err("old read".into()));
    let listing = &data.artifacts.by_agent[&key];
    assert!(
        !listing.read && listing.failed.is_none(),
        "the old answer entered"
    );
    assert!(data.artifacts.reading(&key));
    assert_eq!(data.artifacts.place_reads(), 1);
    // A first page, as a fresh read answers.
    let mut first = Page::default();
    first.fresh = true;
    land(&mut data, new.ticket, Ok(first));
    assert!(data.artifacts.by_agent[&key].read);
    assert!(!data.artifacts.reading(&key));
    assert_eq!(data.artifacts.place_reads(), 0);
    land(&mut data, new.ticket, Err("again".into()));
    assert!(
        data.artifacts.by_agent[&key].failed.is_none(),
        "one answer a read"
    );
}
