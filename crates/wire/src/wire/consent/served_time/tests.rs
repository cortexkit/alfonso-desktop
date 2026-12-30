//! What a paired computer's cards tell of its clock, how the held
//! difference follows it, and that no comparison of two reads sees it.

use std::time::Duration;

use serde_json::{Value, json};

use super::*;
use crate::wire::consent::{
    AnswerRequest, AnswerRequests, Card, Item, ListEvidence, ListPageMode, Update, WatchDelivery,
    card_from_bytes, item, list_features, page, sandbox_escape,
};

const CONSENT: &str = fixture!("served-time-v1/phone-consent.json");
const TOOL: &str = fixture!("served-time-v1/phone-tool-permission.json");
const WORKSHOP: &str = "workshop-fingerprint";
const MINUTE: i64 = 60_000;
/// This computer's time in these tests.
const NOW: i64 = 1_800_000_000_000;

fn book(text: &str) -> Value {
    serde_json::from_str(text).unwrap()
}

fn bytes(value: &Value) -> Vec<u8> {
    serde_json::to_vec(value).unwrap()
}

/// The clock and the cards one recorded list tells, asked for at `sent`.
fn listed(reply: &Value, sent: Instant) -> (Vec<Card>, Option<Reading>) {
    let mut list = ListEvidence::default();
    list.fold_page(&bytes(reply), ListPageMode::Display, |line| {
        panic!("{line}")
    })
    .unwrap();
    list.page_asked_at(sent);
    (list.cards, list.clock)
}

/// Holds what a reading made of `theirs` just now tells, at [`NOW`] here.
fn learn(approvals: &mut Approvals, theirs: i64) -> bool {
    let at = Instant::now();
    approvals.learn_clock_at(Some(WORKSHOP), Reading::new(Some(theirs), at), NOW, at)
}

fn ahead(approvals: &Approvals) -> i64 {
    approvals.clock_on(Some(WORKSHOP)).our_time(0)
}

#[test]
fn every_recorded_step_tells_the_time_left_the_producer_names() {
    let sent = Instant::now();
    let book = book(CONSENT);
    let Item::Changed {
        card: watched,
        served_at,
        ..
    } = item(&bytes(&book["watch_item"])).unwrap()
    else {
        panic!("a changed card");
    };
    let (cards, list) = listed(&book["list"]["reply"], sent);
    let get = bytes(&book["get"]["reply"]);
    let left = |reading: Option<Reading>, after: u64| {
        610_000
            - reading
                .unwrap()
                .their_time(sent + Duration::from_millis(after))
    };
    assert_eq!(watched.expires_at, Some(610_000));
    assert_eq!(left(Reading::new(served_at, sent), 0), 600_000);
    assert_eq!(left(list, 0), 595_000);
    assert_eq!(left(Reading::of_card(&get, sent), 0), 590_000);
    // Counted on from there without another word from that computer.
    assert_eq!(left(list, 5_000), 590_000);
    // The same card at every step, whenever it was read.
    assert_eq!(cards, [*watched.clone()]);
    let without = bytes(&book["get_without_feature"]["reply"]);
    for body in [&get, &without] {
        assert_eq!(card_from_bytes(body).unwrap(), *watched);
    }
    assert!(Reading::of_card(&without, sent).is_none());

    // What answers tell is at its own step too, and it isn't asked for.
    for (step, at) in [
        ("answer", 30_000),
        ("already_answered", 35_000),
        ("conflict", 40_000),
    ] {
        let record = &book[step]["reply"]["result"]["elicitation"];
        assert_eq!(record[MEMBER], at, "{step}");
    }
}

#[test]
fn a_card_that_never_ends_tells_the_time_as_well_and_stays_the_same_card() {
    let sent = Instant::now();
    let book = book(TOOL);
    let (cards, list) = listed(&book["list"]["reply"], sent);
    assert_eq!(list.unwrap().their_time(sent), 15_000);
    let get = bytes(&book["get"]["reply"]);
    assert_eq!(cards, [card_from_bytes(&get).unwrap()]);
    assert_eq!(cards[0].expires_at, None);
    assert_eq!(
        Reading::of_card(&get, sent).unwrap().their_time(sent),
        20_000
    );
}

#[test]
fn the_reads_that_carry_cards_ask_for_the_time_and_the_answers_do_not() {
    assert!(list_features().contains(&FEATURE));
    assert_eq!(
        crate::fleet_secret_card::readback::Fold::new(
            crate::fleet_secret_card::readback::Target::new(
                "el_1",
                crate::fleet_secret_card::samples::card(
                    &crate::fleet_secret_card::samples::record("local-desktop-v4-get.json"),
                )
                .fleet
                .as_deref()
                .unwrap(),
            ),
            NOW,
            crate::wire::consent::Features::default(),
        )
        .first()["clientFeatures"],
        json!(crate::wire::consent::asked_features_for_tests(false))
    );
    let (cards, ..) = page(&bytes(&book(CONSENT)["list"]["reply"])).unwrap();
    let answer = AnswerRequest::new(&cards[0], "allow_once", Vec::new()).unwrap();
    let body: Value = serde_json::from_slice(answer.body()).unwrap();
    assert_eq!(body["params"]["clientFeatures"], json!(["option-group"]));
}

/// The network's way adds to an estimate counted from an arrival, never to
/// one counted from the sending.
#[test]
fn a_reply_is_counted_from_its_sending_and_a_watch_item_from_its_arrival() {
    let sent = Instant::now();
    let arrived = sent + Duration::from_secs(5);
    let mut approvals = Approvals::default();
    // That computer is ten minutes ahead and read its clock a second after
    // the request left; the reply came four seconds later.
    let theirs = NOW + 10 * MINUTE + 1_000;
    approvals.learn_clock_at(
        Some(WORKSHOP),
        Reading::new(Some(theirs), sent),
        NOW + 5_000,
        arrived,
    );
    assert_eq!(ahead(&approvals), -10 * MINUTE - 1_000);
    // It is taken up long after: the wait counts on a clock nobody can set.
    let mut late = Approvals::default();
    late.learn_clock_at(
        Some(WORKSHOP),
        Reading::new(Some(theirs), arrived),
        NOW + 65_000,
        arrived + Duration::from_secs(60),
    );
    assert_eq!(ahead(&late), -10 * MINUTE + 4_000);
}

#[test]
fn the_smallest_difference_is_kept_until_somebody_sets_a_clock() {
    let mut approvals = Approvals::default();
    assert_eq!(ahead(&approvals), 0);
    assert!(learn(&mut approvals, NOW - 10 * MINUTE));
    let held = 10 * MINUTE;
    assert_eq!(ahead(&approvals), held);
    for (off, kept) in [
        (0, true),
        (-999, true),
        (59_999, true),
        (-1_000, false),
        (60_000, false),
    ] {
        let mut approvals = Approvals::default();
        learn(&mut approvals, NOW - held);
        let changed = learn(&mut approvals, NOW - held - off);
        assert_eq!(changed, !kept, "{off}");
        assert_eq!(
            ahead(&approvals),
            if kept { held } else { held + off },
            "{off}"
        );
    }
    // More than a day wrong is still that computer's clock.
    assert!(learn(&mut approvals, NOW + 40 * 24 * 60 * MINUTE));
    assert_eq!(ahead(&approvals), -40 * 24 * 60 * MINUTE);
}

#[test]
fn the_two_directions_undo_each_other() {
    let mut approvals = Approvals::default();
    learn(&mut approvals, NOW - 10 * MINUTE);
    let clock = approvals.clock_on(Some(WORKSHOP));
    assert_eq!(clock.their_time(NOW), NOW - 10 * MINUTE);
    assert_eq!(clock.our_time(clock.their_time(NOW)), NOW);
    assert_eq!(clock.vault_issued_at(NOW), NOW - 10 * MINUTE);
    assert_eq!(Clock::default().vault_issued_at(NOW), NOW);
    assert_eq!(Clock::default().their_time(NOW), NOW);
}

#[test]
fn a_new_link_starts_without_a_difference_and_an_unpaired_computer_has_none() {
    let mut approvals = Approvals::default();
    assert!(!approvals.link_opened(WORKSHOP), "nothing was held");
    learn(&mut approvals, NOW - 10 * MINUTE);
    assert!(approvals.link_opened(WORKSHOP));
    assert_eq!(ahead(&approvals), 0);
    // The first reply over it counts, though it is no smaller than the last.
    assert!(learn(&mut approvals, NOW - 10 * MINUTE - 500));
    assert_eq!(ahead(&approvals), 10 * MINUTE + 500);
    approvals.keep_computers(|_| false);
    assert_eq!(ahead(&approvals), 0);
}

#[test]
fn an_older_approvals_and_an_unreadable_time_tell_nothing() {
    let sent = Instant::now();
    let served = book(CONSENT)["get"]["reply"].clone();
    for told in [
        None,
        Some(json!(null)),
        Some(json!("20000")),
        Some(json!(20000.5)),
        Some(json!(-1)),
        Some(json!(u64::MAX)),
        Some(json!({})),
    ] {
        let mut reply = served.clone();
        let card = reply["result"].as_object_mut().unwrap();
        match &told {
            None => card.remove(MEMBER),
            Some(told) => card.insert(MEMBER.into(), told.clone()),
        };
        assert!(Reading::of_card(&bytes(&reply), sent).is_none(), "{told:?}");
        let (cards, clock) = listed(&json!({"result": {"records": [reply["result"]]}}), sent);
        assert!(clock.is_none(), "{told:?}");
        assert_eq!(cards, [card_from_bytes(&bytes(&served)).unwrap()]);
        let mut approvals = Approvals::default();
        assert!(!approvals.learn_clock(Some(WORKSHOP), clock, NOW));
        assert_eq!(approvals.clock_on(Some(WORKSHOP)), Clock::default());
    }
}

/// This computer's cards are on its own clock, whatever they carry.
#[test]
fn this_computers_own_cards_are_untouched_by_the_time_they_carry() {
    let page = bytes(&book(CONSENT)["list"]["reply"]);
    let delivery = WatchDelivery::listed_for_tests(&[&page], Some(4)).unwrap();
    assert!(delivery.clock().is_some());
    let mut approvals = Approvals::default();
    assert!(!approvals.learn_clock(None, delivery.clock(), NOW));
    approvals.apply_watch_delivery_at(None, None, Some(4), delivery);
    let clock = approvals.clock_of("el_1");
    assert_eq!(
        (clock.their_time(NOW), clock.our_time(610_000)),
        (NOW, 610_000)
    );
}

#[test]
fn a_list_of_several_pages_tells_the_nearest_of_them() {
    let sent = Instant::now();
    let mut list = ListEvidence::default();
    let book = book(CONSENT);
    for (served_at, after) in [(20_000, 0), (22_500, 2_000), (24_000, 4_000)] {
        let mut record = book["get"]["reply"]["result"].clone();
        record["elicitationId"] = json!(format!("el-{served_at}"));
        record[MEMBER] = json!(served_at);
        list.fold_page(
            &bytes(&json!({"records": [record]})),
            ListPageMode::Display,
            |line| panic!("{line}"),
        )
        .unwrap();
        list.page_asked_at(sent + Duration::from_millis(after));
    }
    let told = list.clock.unwrap();
    assert_eq!(told.their_time(sent + Duration::from_secs(4)), 24_500);
}

/// The original bytes tell two filings of a permission apart. The time a
/// card was read is among them, wherever it stands.
#[test]
fn two_reads_of_a_permission_that_differ_only_in_the_time_are_the_same_card() {
    let suite: Value = book(fixture!("bot-grants-served-v1/cases.json"));
    let served = suite["cases"][0]["paired_desktop_get"]["reply"]["result"].to_string();
    let original = card_from_bytes(served.as_bytes()).unwrap();
    assert!(original.grant_review().is_some());
    let inner = served.strip_prefix('{').unwrap();
    let last = served.strip_suffix('}').unwrap();
    let kind = r#""state":"pending","#;
    assert_eq!(served.matches(kind).count(), 1);
    for at in [1, 20_000_000] {
        let member = format!(r#""{MEMBER}":{at}"#);
        for read in [
            format!("{{{member},{inner}"),
            served.replace(kind, &format!("{kind}{member},")),
            format!("{last},{member}}}"),
        ] {
            let card = card_from_bytes(read.as_bytes()).unwrap();
            assert_eq!(
                card.grant_frame_fingerprint(),
                original.grant_frame_fingerprint()
            );
            assert!(card == original, "the same review: {member}");
        }
    }
    // Everything else still tells two filings apart, the time beside it or not.
    let other = served.replace(kind, &format!(r#"{kind}"other":1,"{MEMBER}":1,"#));
    assert_ne!(
        card_from_bytes(other.as_bytes())
            .unwrap()
            .grant_frame_fingerprint(),
        original.grant_frame_fingerprint()
    );
}

fn command(served_at: Option<i64>) -> Card {
    let book = book(fixture!("sandbox-escape-v1/cases.json"));
    let mut record = book["desktop-get"]["reply"]["result"].clone();
    if let Some(at) = served_at {
        record[MEMBER] = json!(at);
    }
    card_from_bytes(&bytes(&record)).unwrap()
}

#[test]
fn two_reads_of_a_command_that_differ_only_in_the_time_are_the_same_card() {
    assert_eq!(command(None), command(Some(1)));
    assert_eq!(command(Some(1)), command(Some(2)));
}

/// Approvals hold a card read again as the one they had: nothing to draw,
/// and the same difference between the clocks.
#[test]
fn reads_that_differ_only_in_the_time_change_nothing_held() {
    let suite: Value = book(fixture!("bot-grants-served-v1/cases.json"));
    let grant = &suite["cases"][0]["paired_desktop_get"]["reply"]["result"];
    let fleet = crate::fleet_secret_card::samples::record("local-desktop-v4-get.json");
    let consent = book(CONSENT)["get"]["reply"]["result"].clone();
    let page = |at: i64| {
        let records: Vec<Value> = [grant, &fleet, &consent]
            .into_iter()
            .cloned()
            .enumerate()
            .map(|(at_row, mut record)| {
                record["elicitationId"] = json!(format!("el-{at_row}"));
                record[MEMBER] = json!(at);
                record
            })
            .collect();
        bytes(&json!({"result": {"records": records}}))
    };
    let mut approvals = Approvals::default();
    let mut read = |at: i64, now: i64| {
        let delivery = WatchDelivery::listed_for_tests(&[&page(at)], None).unwrap();
        let clock = approvals.learn_clock(Some(WORKSHOP), delivery.clock(), now);
        approvals.apply_watch_delivery_at(Some(WORKSHOP), None, Some(9), delivery) || clock
    };
    assert!(read(NOW - 10 * MINUTE, NOW));
    assert!(!read(NOW - 9 * MINUTE, NOW + MINUTE), "a minute later");
    assert!(!read(NOW - 9 * MINUTE - 900, NOW + MINUTE), "a slow answer");
    assert_eq!(approvals.cards.len(), 3);
}

/// A command on a computer whose clock is ten minutes behind can be allowed
/// until it ends there, and one on a computer ten minutes ahead no longer
/// than that.
#[test]
fn a_command_is_offered_by_the_clock_of_its_own_computer() {
    let card = command(None);
    let end = card.expires_at.unwrap();
    for theirs_ahead in [-10 * MINUTE, 10 * MINUTE] {
        let mut approvals = Approvals::default();
        approvals.apply_there(WORKSHOP, Update::All(vec![card.clone()]));
        let at = Instant::now();
        // Their clock says a minute before the end.
        let ours = end - MINUTE - theirs_ahead;
        approvals.learn_clock_at(
            Some(WORKSHOP),
            Reading::new(Some(end - MINUTE), at),
            ours,
            at,
        );
        let offers = |ours: i64| {
            let now = approvals.clock_of(&card.id).their_time(ours);
            sandbox_escape::offers(&card, sandbox_escape::Choice::RunOnce, true, now)
                && AnswerRequest::command(
                    &card,
                    sandbox_escape::Choice::RunOnce,
                    false,
                    true,
                    now,
                    &AnswerRequests::default(),
                )
                .is_ok()
        };
        assert!(offers(ours), "{theirs_ahead}");
        assert!(offers(ours + MINUTE - 1));
        assert!(!offers(ours + MINUTE));
    }
}

/// A page that still shows the last minute must know that a card is newer
/// than the time it shows, by the clock of the computer that filed it.
#[test]
fn a_card_filed_since_the_time_shown_is_told_by_its_own_computers_clock() {
    let filed = |at: i64| {
        let mut card = command(None);
        card.created_at = at;
        card
    };
    let since = |approvals: &Approvals| approvals.filed_between(NOW, NOW + MINUTE);
    let mut here = Approvals::default();
    for (at, newer) in [
        (NOW - 1, false),
        (NOW, false),
        (NOW + 1, true),
        (NOW + MINUTE, true),
        (NOW + MINUTE + 1, false),
    ] {
        here.apply(Update::All(vec![filed(at)]));
        assert_eq!(since(&here), newer, "{at}");
    }
    // Ten minutes behind, that computer files a card half a minute from now.
    let mut there = Approvals::default();
    let theirs = NOW - 10 * MINUTE;
    there.apply_there(WORKSHOP, Update::All(vec![filed(theirs + MINUTE / 2)]));
    assert!(!since(&there), "its clock isn't known yet");
    learn(&mut there, theirs);
    assert!(since(&there));
}
