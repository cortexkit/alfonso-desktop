//! What Budgets says of the midnight that starts the day, from the Spending
//! Tracker's recorded replies.

use serde_json::Value;

use super::day_start::{Line, Zones, choices, found_by};
use super::*;

/// One computer, which counts in UTC, and nobody else.
const ALONE: &str = fixture!("budget-fleet-v1.3/status-local.reply.json");
/// Two computers in Madrid's.
const SAME: &str = fixture!("budget-fleet-v1.3/status-shared-zone.reply.json");
/// The same two and one in New York's.
const APART: &str = fixture!("budget-fleet-v1.3/status-zone-mismatch.reply.json");
/// This computer in Madrid's zone and Workshop Desk in London's.
const LONDON: &str = fixture!("budget-fleet-v1.4/status-time-zone-differs.reply.json");
/// Another computer whose Spending Tracker is too old to name its zone.
const OLDER: &str = fixture!("budget-fleet-v1.4/status-older-tracker.reply.json");

const MADRID: &str = "The day starts at midnight in Europe/Madrid.";
const EACH: &str = "Each computer\u{2019}s day starts at midnight in its own time zone.";

fn recorded(reply: &str, change: impl FnOnce(&mut Value)) -> Status {
    let mut reply: Value = serde_json::from_str(reply).unwrap();
    change(&mut reply["result"]);
    let bytes = serde_json::to_vec(&reply).unwrap();
    wire::status_reply(&bytes).unwrap().0
}

fn shares(zone: Option<&str>) -> Zones {
    Zones {
        shared: zone.map(str::to_owned),
        local: None,
    }
}

fn says(zones: &Zones, status: Option<&Status>) -> Option<String> {
    Line::of(zones, status).map(|line| line.words())
}

#[test]
fn the_line_names_a_zone_only_where_it_counts_on_every_computer() {
    let nobody = shares(None);
    for (reply, words) in [
        (ALONE, "The day starts at midnight in UTC."),
        (SAME, MADRID),
    ] {
        let status = recorded(reply, |_| {});
        assert_eq!(says(&nobody, Some(&status)).as_deref(), Some(words));
    }
    let apart = recorded(APART, |_| {});
    assert_eq!(says(&nobody, Some(&apart)).as_deref(), Some(EACH));
    // One that doesn't say its zone may have another.
    let older = recorded(OLDER, |reply| {
        let computers = reply["computers"].as_array_mut().unwrap();
        computers[1].as_object_mut().unwrap().remove("time_zone");
    });
    assert_eq!(says(&nobody, Some(&older)).as_deref(), Some(EACH));

    // A shared zone counts whatever the last reports said.
    let shared = shares(Some("Europe/Madrid"));
    for status in [Some(&apart), None] {
        assert_eq!(says(&shared, status).as_deref(), Some(MADRID));
    }
    // Without a report, and without a zone in it, nothing is claimed.
    let silent = recorded(ALONE, |reply| {
        reply.as_object_mut().unwrap().remove("time_zone");
    });
    assert_eq!(says(&nobody, None), None);
    assert_eq!(says(&nobody, Some(&silent)), None);
}

#[test]
fn a_computer_with_a_zone_of_its_own_is_told_from_one_that_has_none() {
    let status = recorded(LONDON, |_| {});
    let mut gaps = Vec::new();
    let found = computers::computers(&status, &Machines::default(), (false, false), &mut gaps);
    let [this, other] = found.rows.as_slice() else {
        panic!("two computers: {:?}", found.rows);
    };
    assert_eq!(
        (this.time_zone(), other.time_zone()),
        (None, Some("Europe/London"))
    );
    let said = |machine: &computers::Machine, own| machine.set_differently(own);
    assert_eq!(
        said(other, false),
        [(
            "A day on Workshop Desk starts at another hour. It uses the time zone Europe/London."
                .to_owned(),
            true
        )]
    );
    assert_eq!(
        said(other, true),
        [(
            "Workshop Desk has its own time zone, Europe/London, so its day starts at another \
             hour. Change it there, in Budgets \u{2192} This computer."
                .to_owned(),
            true
        )]
    );
    assert!(said(this, true).is_empty());

    // A shared zone brings no days together while this computer keeps to a
    // zone of its own beside it.
    let zones = |shared: Option<&str>, local: Option<&str>| Zones {
        shared: shared.map(str::to_owned),
        local: local.map(str::to_owned),
    };
    let madrid = Some("Europe/Madrid");
    assert!(day_start::helps(&zones(None, None)));
    assert!(!day_start::helps(&zones(madrid, None)));
    assert!(day_start::helps(&zones(None, madrid)));
    assert!(!day_start::helps(&zones(madrid, Some("Europe/London"))));
}

#[test]
fn this_computers_page_says_its_own_zone_and_else_only_what_the_title_cannot() {
    let status = recorded(SAME, |_| {});
    let zones = |shared: Option<&str>, local: Option<&str>| Zones {
        shared: shared.map(str::to_owned),
        local: local.map(str::to_owned),
    };
    let london = Some("Europe/London");
    let own = zones(Some("Europe/Madrid"), london);
    for titled in [true, false] {
        assert_eq!(
            day_start::here(&own, Some(&status), titled),
            Some((
                "The day starts at midnight in Europe/London on this computer.".to_owned(),
                true
            ))
        );
    }
    // Without a shared zone there is nothing to go back to.
    for plain in [
        zones(None, None),
        zones(Some("Europe/Madrid"), None),
        zones(None, london),
    ] {
        assert_eq!(day_start::here(&plain, Some(&status), true), None);
        assert_eq!(
            day_start::here(&plain, Some(&status), false),
            Some((MADRID.to_owned(), false))
        );
        assert_eq!(day_start::here(&plain, None, false), None);
    }
}

#[test]
fn the_list_starts_with_this_computer_and_picks_the_shared_zone() {
    let (zones, picked) = choices(Some("Europe/Madrid"), None);
    assert_eq!(zones[0], "Europe/Madrid");
    assert_eq!(picked, Some(0));
    let madrid = zones.iter().filter(|zone| *zone == "Europe/Madrid");
    assert_eq!(madrid.count(), 1);
    assert!(zones.len() > 400, "the standard names");
    assert!(zones.iter().any(|zone| zone == "UTC"));

    let (zones, picked) = choices(Some("Europe/Madrid"), Some("America/New_York"));
    assert_eq!(zones[0], "Europe/Madrid");
    assert_eq!(zones[picked.unwrap()], "America/New_York");
    // A zone this list doesn't know still stands in it, picked.
    let (zones, picked) = choices(Some("UTC"), Some("Mars/Olympus"));
    assert_eq!(zones[0], "UTC");
    assert_eq!(zones[picked.unwrap()], "Mars/Olympus");

    assert_eq!(found_by("America/New_York"), "New York America");
    assert_eq!(
        found_by("America/Argentina/Buenos_Aires"),
        "Buenos Aires Argentina America"
    );
}

#[test]
fn every_listed_name_has_the_form_of_a_zone() {
    let (zones, _) = choices(None, None);
    assert!(zones.iter().all(|zone| day_start::is_name(zone)));
    for other in ["", "Europe/", "/Madrid", "Europe//Madrid", "my zone", "9am"] {
        assert!(!day_start::is_name(other), "{other:?}");
    }
}
