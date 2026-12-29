//! Each paired computer's own list of what's installed, read for the
//! result of a saved choice: once per connection while a window shows the
//! result, again when its watch says it changed, forgotten once none does, and a reply over a connection since
//! replaced is dropped.

use alfonso_core::wire::projects::kinds::Answer;
use std::sync::{Arc, Mutex};

use super::*;

/// The recorded list a paired desktop answered with.
const INSTALLED: &str = include_str!("../../../../fixtures/catalog-review-v2/cto-pair.json");

fn recorded_list() -> Vec<u8> {
    let rows: Vec<serde_json::Value> = serde_json::from_str(INSTALLED).unwrap();
    rows.into_iter()
        .find(|row| row["case"] == "installed-on-desktop")
        .unwrap()["reply_bytes"]
        .as_str()
        .unwrap()
        .as_bytes()
        .to_vec()
}

/// An app with the paired computer `computer` reachable, whose list reads
/// are kept in the returned list and answered as recorded.
fn paired(computer: &str) -> (App, Arc<Mutex<Vec<String>>>) {
    let mut s = App::new();
    s.data.scene_paired(computer);
    let reads = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&reads);
    Shown::quiet(&mut s.data.cloud_catalog).paired_calls = Some(Arc::new(move |computer| {
        kept.lock().unwrap().push(computer.to_owned());
        Ok(recorded_list())
    }));
    (s, reads)
}

/// Applies every answer that arrived.
fn arrive(s: &mut App) {
    let events = std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).events);
    for event in events {
        if let CatalogEvent::Review(event) = event {
            Shown::apply(&mut s.data.cloud_catalog, |held: &mut Held| {
                apply(held, event)
            });
        }
    }
}

#[test]
fn a_paired_computer_is_read_once_while_shown_and_forgotten_after() {
    let (mut s, reads) = paired("desk");
    poll_paired(&mut s, false);
    assert!(reads.lock().unwrap().is_empty(), "nothing shows a result");
    poll_paired(&mut s, true);
    poll_paired(&mut s, true);
    arrive(&mut s);
    poll_paired(&mut s, true);
    assert_eq!(
        *reads.lock().unwrap(),
        ["desk"],
        "one read for one connection"
    );
    let held = &s.data.cloud_catalog.reviews.paired;
    assert!(matches!(held.get("desk"), Some((_, Listed::Read(list))) if !list.rows.is_empty()));
    poll_paired(&mut s, false);
    assert!(s.data.cloud_catalog.reviews.paired.is_empty());
    poll_paired(&mut s, true);
    assert_eq!(reads.lock().unwrap().len(), 2, "shown again, read again");
}

/// The first read comes before the other computer has switched to the new
/// version. Its watch says when the list changed, and the row follows;
/// what a watch over a replaced connection says reads nothing.
#[test]
fn a_paired_computers_list_is_read_again_when_its_watch_says_it_changed() {
    let (mut s, reads) = paired("desk");
    Shown::quiet(&mut s.data.cloud_catalog).paired_calls = Some({
        let reads = Arc::clone(&reads);
        Arc::new(move |computer| {
            let mut reads = reads.lock().unwrap();
            reads.push(computer.to_owned());
            Ok(if reads.len() == 1 {
                br#"{"result":{"packages":[]}}"#.to_vec()
            } else {
                recorded_list()
            })
        })
    });
    poll_paired(&mut s, true);
    arrive(&mut s);
    let number = s.data.cloud_catalog.reviews.paired["desk"].0;
    let rows = |s: &App| match &s.data.cloud_catalog.reviews.paired["desk"].1 {
        Listed::Read(list) => list.rows.len(),
        other => panic!("{other:?}"),
    };
    assert_eq!(rows(&s), 0);

    Shown::quiet(&mut s.data.cloud_catalog)
        .events
        .push(CatalogEvent::Review(Event::Changed(
            "desk".into(),
            number + 1,
        )));
    arrive(&mut s);
    poll_paired(&mut s, true);
    assert_eq!(reads.lock().unwrap().len(), 1, "another connection's watch");
    Shown::quiet(&mut s.data.cloud_catalog)
        .events
        .push(CatalogEvent::Review(Event::Changed("desk".into(), number)));
    arrive(&mut s);
    poll_paired(&mut s, true);
    assert_eq!(rows(&s), 0, "the rows stay until the new answer");
    arrive(&mut s);
    assert!(rows(&s) > 0);
    poll_paired(&mut s, true);
    assert_eq!(reads.lock().unwrap().len(), 2, "one read for one notice");
}

#[test]
fn a_reply_over_a_replaced_connection_changes_nothing() {
    let (mut s, _) = paired("desk");
    poll_paired(&mut s, true);
    let number = s.data.cloud_catalog.reviews.paired["desk"].0;
    let before = s.data.cloud_catalog.reviews.paired.clone();
    let read = s.data.cloud_catalog.reviews.paired_reads["desk"];
    let late = Event::Installed(
        "desk".into(),
        number + 1,
        read,
        Ok(Vec::new().into()),
        Box::new(Answer::Read(Vec::new())),
    );
    let changed = apply(Shown::quiet(&mut s.data.cloud_catalog), late);
    assert!(!changed);
    let other = Event::Installed(
        "elsewhere".into(),
        number,
        read,
        Ok(Vec::new().into()),
        Box::new(Answer::Read(Vec::new())),
    );
    assert!(!apply(Shown::quiet(&mut s.data.cloud_catalog), other));
    assert_eq!(s.data.cloud_catalog.reviews.paired, before);
}

/// Leaving the result and coming back over the same connection is a new
/// read: the first visit's answer, arriving late, never replaces what the
/// new read answered, whether that was a list or a failure.
#[test]
fn an_answer_to_an_earlier_visit_is_dropped_even_over_the_same_connection() {
    for fresh_fails in [true, false] {
        let (mut s, reads) = paired("desk");
        poll_paired(&mut s, true);
        let late = std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).events);
        assert_eq!(late.len(), 1);
        poll_paired(&mut s, false);
        // The second visit's answer differs from the first's: a failure,
        // or an empty list.
        Shown::quiet(&mut s.data.cloud_catalog).paired_calls = Some(Arc::new(move |_| {
            if fresh_fails {
                Err(CallError::NotSent("the computer didn't answer".into()))
            } else {
                Ok(br#"{"result":{"packages":[]}}"#.to_vec())
            }
        }));
        poll_paired(&mut s, true);
        arrive(&mut s);
        let fresh = s.data.cloud_catalog.reviews.paired["desk"].1.clone();
        let expected = if fresh_fails {
            Listed::Failed
        } else {
            Listed::Read(Vec::new().into())
        };
        assert_eq!(fresh, expected);
        Shown::quiet(&mut s.data.cloud_catalog).events.extend(late);
        arrive(&mut s);
        assert_eq!(
            s.data.cloud_catalog.reviews.paired["desk"].1, fresh,
            "an answer to the first visit replaced the second's"
        );
        assert_eq!(reads.lock().unwrap().len(), 1);
    }
}

/// When an approval's outcome changes, each computer's list read for the
/// choice before it is forgotten, and an answer still on its way for it is
/// dropped; the list is read again only while a result is shown.
#[test]
fn a_changed_outcome_forgets_each_computers_list_until_shown_again() {
    let (mut s, reads) = paired("desk");
    poll_paired(&mut s, true);
    let late = std::mem::take(&mut Shown::quiet(&mut s.data.cloud_catalog).events);
    Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .paired
        .insert("other".into(), (0, Listed::Failed));
    // Any change to an approval's outcome stands for a new saved choice.
    Shown::quiet(&mut s.data.cloud_catalog)
        .reviews
        .forget_paired(true);
    assert!(s.data.cloud_catalog.reviews.paired.is_empty());
    Shown::quiet(&mut s.data.cloud_catalog).events.extend(late);
    arrive(&mut s);
    assert!(
        s.data.cloud_catalog.reviews.paired.is_empty(),
        "an answer for the earlier choice came back"
    );
    assert_eq!(reads.lock().unwrap().len(), 1, "nothing read while hidden");
    poll_paired(&mut s, true);
    assert_eq!(reads.lock().unwrap().len(), 2);
}

/// A review is prepared and read back with what this app accepts only where
/// this computer's service says it looks at that. To any other service, and
/// to a paired computer, the same bytes go out as ever.
#[test]
fn a_review_says_what_the_app_accepts_only_where_the_service_offers_it() {
    use alfonso_core::wire::projects::review::{Change, ReviewId};
    let review = ReviewId::try_from("review-1".to_owned()).unwrap();
    let plain = [
        wire::prepare(
            Change::Add {
                name: "@example/skill-plugin-set",
                version: "1.0.0",
            },
            None,
        ),
        wire::get(&review),
    ];
    let mut s = App::new();
    for request in &plain {
        assert_eq!(accepting(&s, request.clone()).body(), request.body());
    }
    Shown::quiet(&mut s.data.cloud_catalog).shared_lists = true;
    for request in &plain {
        let sent = accepting(&s, request.clone());
        assert_eq!(
            sent.params()["accepts"],
            serde_json::json!(["picks.packages", "flow.growth_text", "package.changelog"])
        );
    }
    // A service that offers lists with permissions to sign changes nothing
    // until this app offers them, too.
    let before: Vec<_> = plain.iter().map(|one| accepting(&s, one.clone())).collect();
    Shown::quiet(&mut s.data.cloud_catalog).signed_picks = true;
    for (request, before) in plain.iter().zip(&before) {
        assert_eq!(accepting(&s, request.clone()).body(), before.body());
    }
    let _offered = alfonso_core::permission_sign::offer_for_tests(true);
    for request in &plain {
        let sent = accepting(&s, request.clone());
        assert_eq!(
            sent.params()["accepts"],
            serde_json::json!([
                "picks.packages",
                "flow.growth_text",
                "package.changelog",
                "picks.grant"
            ])
        );
    }
}

/// A read that fails says nothing of what is installed there, so the rows of
/// the one before stand.
#[test]
fn a_failed_reread_leaves_a_computers_rows_standing() {
    let (mut s, _) = paired("desk");
    poll_paired(&mut s, true);
    arrive(&mut s);
    let (number, before) = s.data.cloud_catalog.reviews.paired["desk"].clone();
    assert!(matches!(&before, Listed::Read(list) if !list.rows.is_empty()));
    let held = Shown::quiet(&mut s.data.cloud_catalog);
    held.paired_calls = Some(Arc::new(|_| {
        Err(CallError::NotSent("the computer didn't answer".into()))
    }));
    let changed = Event::Changed("desk".into(), number);
    held.events.push(CatalogEvent::Review(changed));
    arrive(&mut s);
    poll_paired(&mut s, true);
    let out = &s.data.cloud_catalog.events;
    assert_eq!(out.len(), 1, "it was read again");
    arrive(&mut s);
    assert_eq!(s.data.cloud_catalog.reviews.paired["desk"].1, before);
}
