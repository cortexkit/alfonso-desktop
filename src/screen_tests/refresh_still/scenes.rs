//! The dialogs' scenes, each a dialog filled as its own reads fill it. What
//! the app reads for every window goes on behind a dialog, and none of it may
//! move the dialog.

use alfonso_core::wire::{Link, consent, snapshot, steps};

use super::*;
use crate::source::connection::connection_changed;

type Step = (&'static str, fn(&mut App));

/// What the feeds that run whatever the window shows write when nothing
/// changed.
const FEEDS: &[Step] = &[
    ("the asks can't be read", |s| {
        s.data
            .apply_asks(snapshot::Update::Failed("It didn’t answer.".into()));
    }),
    ("the same asks", |s| {
        let rows = s.data.asks.pending.rows.values().cloned().collect();
        s.data.apply_asks(snapshot::Update::All { rows, at: None });
    }),
    ("the approvals can't be read", |s| {
        s.data
            .apply_approval(consent::Update::Failed("It didn’t answer.".into()));
    }),
    ("the notices can't be read", |s| {
        s.data
            .apply_notices(snapshot::Update::Failed("It didn’t answer.".into()));
    }),
    ("the modules' health can't be read", |s| {
        s.data.apply_health(Err("It didn’t answer.".into()));
    }),
    ("the step feed waits", |s| {
        let state = steps::FeedState::Retrying("It didn’t answer.".into());
        s.data.receive_step(steps::Event::State(state));
    }),
    ("the connection drops", |s| {
        connection_changed(&mut s.data, subc_client_rs::ConnectionState::Dropped);
    }),
    ("the connection is back", |s| {
        let state = subc_client_rs::ConnectionState::Restored { epoch: 2 };
        connection_changed(&mut s.data, state);
    }),
    ("the same link", |s| {
        let link = Link::clone(&s.data.link);
        s.data.set_trying_link(true);
        s.data.apply_link_answer(link);
    }),
];

/// Dialogs that rest on what one connection or one full list said, so that
/// without it they say so, or read it again: reviews of a write, and what
/// the modules on this computer serve. Each is named by how its scenes
/// begin, with the feeds that count for it.
const TIED: &[(&str, &str)] = &[
    ("approval-email", "connection"),
    ("approval-temporary", "connection"),
    ("budget-lists", "connection"),
    ("budgets-review", "connection"),
    ("catalog-", "connection"),
    ("details-archive", "asks"),
    ("details-long", "asks"),
    ("details-retire", "asks"),
    ("fleet-local", "connection"),
    ("hire-", "asks"),
    ("media-budgets", "connection"),
    ("permission-", "connection"),
    ("persona-config", "connection"),
    ("persona-editor", "connection"),
    ("settings-spending", "connection"),
];

/// How many tests share the scenes, to run beside each other.
const PARTS: usize = 6;

/// Every scene that shows a dialog, but those over the Settings page: the
/// place's own pages are looked at on their own.
fn look_at(part: usize) {
    let mut faults = Vec::new();
    let mut looked = Vec::new();
    let mut restless = Vec::new();
    for (at, (name, show)) in crate::scene_table::picture_scenes().iter().enumerate() {
        if at % PARTS != part {
            continue;
        }
        let mut rt = super::super::window_of((1400., 1000.));
        rt.update(|s, _| show(s));
        super::super::settle(&mut rt, 4);
        let window = rt.state.windows.first();
        if window.dialog.is_none() || window.view.id == "Settings" {
            continue;
        }
        let within = [crate::dialog::SURFACE.to_owned()];
        let Some(mut still) = Still::rested(&mut rt, name, &within, &[]) else {
            restless.push(*name);
            continue;
        };
        for (what, step) in FEEDS {
            let tied =
                |(scene, feed): &(&str, &str)| name.starts_with(scene) && what.contains(feed);
            if TIED.iter().any(tied) {
                rt.update(|s, _| step(s));
                rt.frame(0.);
                still.rest_anew(&mut rt);
                continue;
            }
            still.during(&mut rt, what, |rt| {
                rt.update(|s, _| step(s));
                rt.frame(0.);
            });
        }
        faults.extend(still.faults());
        looked.push(*name);
    }
    println!("LOOKED {} dialogs: {looked:?}", looked.len());
    println!("LEFT OUT, nothing at rest: {restless:?}");
    assert!(looked.len() > 10, "{looked:?}");
    assert_still(faults);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run ALFONSO_TESTS=screens cargo test --locked --bin alfonso-desktop -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_1() {
    look_at(0);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run ALFONSO_TESTS=screens cargo test --locked --bin alfonso-desktop -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_2() {
    look_at(1);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run ALFONSO_TESTS=screens cargo test --locked --bin alfonso-desktop -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_3() {
    look_at(2);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run ALFONSO_TESTS=screens cargo test --locked --bin alfonso-desktop -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_4() {
    look_at(3);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run ALFONSO_TESTS=screens cargo test --locked --bin alfonso-desktop -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_5() {
    look_at(4);
}

#[test]
#[ignore = "draws 1,400 scenes, ten minutes on eight CPUs; run ALFONSO_TESTS=screens cargo test --locked --bin alfonso-desktop -- --ignored dialogs_stay_still"]
fn dialogs_stay_still_while_the_feeds_behind_them_are_read_again_6() {
    look_at(5);
}
