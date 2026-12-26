//! A paired computer whose clock is wrong: its card ends when that computer
//! says, in the title bar's list and in the card's dialog, and a card read
//! again only later is no news to either.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::gate::Gate;

use super::*;
use crate::shown::Shown;

const MINUTE: i64 = 60_000;
/// This computer's time.
const NOW: i64 = 1_800_000_000_000;

/// The recorded card Approvals serves, ending `left` from the moment
/// `served_at` on its own computer's clock.
fn record(served_at: i64, left: i64) -> Value {
    let book = json_of(include_str!(
        "../../../../fixtures/served-time-v1/phone-consent.json"
    ));
    let mut record = book["get"]["reply"]["result"].clone();
    record["elicitationId"] = json!(CARD);
    record["servedAtMs"] = json!(served_at);
    record["expiresAtMs"] = json!(served_at + left);
    record
}

/// A window paired with Test VM, whose clock says `theirs` while this
/// computer's says [`NOW`], listing one card that ends in five minutes, and
/// Test VM's watch.
fn paired_at(theirs: i64) -> (Paired, tokio::sync::mpsc::UnboundedSender<Vec<u8>>) {
    let vm = Recorder::new();
    let events = vm.live_events("consent.watch_pending");
    events.send(bytes(&json!({"type": "reread"}))).unwrap();
    vm.reply(
        "consent.list_pending",
        bytes(&json!({"result": {"records": [record(theirs, 5 * MINUTE + 2_000)]}})),
    );
    let link = vm.link();
    let mut w = window_with(move |s, _| {
        s.test_clock = Some(Rc::new(Cell::new(NOW)));
        s.model.now = NOW;
        s.data.links.stand_in(
            &[(WORKSHOP, WORKSHOP_BOX)],
            [(WORKSHOP.to_owned(), Some(link))],
        );
    });
    w.until("Test VM's card among the approvals", |rt| {
        rt.state.model.asks.iter().any(|ask| ask.id == CARD)
    });
    w.rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    (w, events)
}

fn listed(rt: &Runtime<App>) -> bool {
    let s = &rt.state;
    crate::approvals_panel::ordered(s).iter().any(|approval| {
        approval.target() == alfonso_core::panes::approvals_panel::Target::Ask(CARD.into())
    })
}

/// Moves this computer's clock to `at`, as its minute does.
fn clock(w: &mut Paired, at: i64) {
    w.rt.update(|s, _| {
        s.test_clock.as_ref().unwrap().set(at);
        s.model.now = at;
        s.model.asks = crate::source::model(&s.data, at).asks;
    });
    w.idle();
}

#[test]
fn a_card_shows_the_time_it_really_has_and_stays_until_it_really_ends() {
    for skew in [-10 * MINUTE, 10 * MINUTE] {
        let (mut w, _events) = paired_at(NOW + skew);
        open_from_the_bar(&mut w);
        w.until("the time the card has", |rt| drawn(rt, "5m left"));
        clock(&mut w, NOW + 4 * MINUTE);
        assert!(listed(&w.rt), "{skew}: it has a minute left");
        assert!(drawn(&w.rt, "1m left"), "{skew}");
        clock(&mut w, NOW + 5 * MINUTE + 3_000);
        assert!(!listed(&w.rt), "{skew}: it ended there");
    }
}

/// Test VM's watch says the same card again a minute later by both clocks:
/// nothing about the card, its dialog or the list is written again. A clock
/// that somebody set is news.
#[test]
fn a_card_read_again_later_redraws_nothing_until_a_clock_is_set() {
    let theirs = NOW - 10 * MINUTE;
    let (mut w, events) = paired_at(theirs);
    open_from_the_bar(&mut w);
    let end = 5 * MINUTE + 2_000;
    let observed = |rt: &Runtime<App>| rt.state.data.approvals.observed[CARD];
    let again = |w: &mut Paired, served_at: i64, cursor: u64| {
        let mut card = record(theirs, end);
        card["servedAtMs"] = json!(served_at);
        let before = observed(&w.rt);
        events
            .send(bytes(
                &json!({"type": "changed", "card": card, "cursor": cursor}),
            ))
            .unwrap();
        w.until("the card again", |rt| observed(rt) > before);
    };
    let version = |w: &Paired| Shown::version(&w.rt.state.data.approvals);
    let before = version(&w);
    w.rt.update(|s, _| s.test_clock.as_ref().unwrap().set(NOW + MINUTE));
    again(&mut w, theirs + MINUTE, 1);
    assert_eq!(version(&w), before, "the same card, read later");
    assert!(drawn(&w.rt, "5m left"), "the shared clock hasn't moved");
    // That computer's clock is set right: the card has long ended there.
    again(&mut w, NOW + MINUTE, 2);
    assert!(version(&w) > before);
    assert!(!listed(&w.rt));
}

/// The time that the pages show moves once a minute. A card that was filed
/// since then takes it along: by the older time the card would lie in the
/// future, and its Allow would be missing until the next minute.
#[test]
fn a_card_filed_since_the_last_minute_brings_the_time_with_it() {
    for skew in [-10 * MINUTE, 0, 10 * MINUTE] {
        let (mut w, events) = paired_at(NOW + skew);
        let late = 20_000;
        w.rt.update(move |s, _| s.test_clock.as_ref().unwrap().set(NOW + late));
        let theirs = NOW + skew + late;
        let mut card = record(theirs, 5 * MINUTE + 2_000);
        card["elicitationId"] = json!("new-card");
        card["createdAtMs"] = json!(theirs);
        events
            .send(bytes(
                &json!({"type": "changed", "card": card, "cursor": 1}),
            ))
            .unwrap();
        w.until("the new card", |rt| {
            rt.state.data.approvals.cards.contains_key("new-card")
        });
        let s = &w.rt.state;
        let filed = s.data.approvals.cards["new-card"].created_at;
        let shown = s
            .data
            .approvals
            .clock_of("new-card")
            .their_time(s.model.now);
        assert!(filed <= shown, "{skew}: filed {} ms ahead", filed - shown);
    }
}
