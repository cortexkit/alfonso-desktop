use alfonso_core::wire::{Op, computer_add as add};
use serde_json::json;

use crate::screen_tests::{click, rect_of, settle, window_of};
use crate::source::computer_add::{capability, disconnected, play_read as answer, reads_paused};
use crate::source::quick_sessions::tests::Rig;
use crate::state::App;

#[test]
fn computer_add_refused_watch_and_first_read_pause_across_twenty_window_polls() {
    let mut rig = Rig::with_service();
    let epoch = rig.service().consumer.current_epoch();
    let watch = Op::CallosumComputerAddWatch.name();
    let read = Op::CallosumComputerAddRead.name();
    rig.service().script.queue_refusal(watch, "fed_not_ready");
    rig.service().script.queue_refusal(read, "fed_not_ready");
    rig.rt.update(|s, _| {
        crate::live_computers_scene(s);
        capability(&mut s.data, epoch, true, true);
    });
    rig.until("both refused computer-add reads to pause", |rig| {
        reads_paused(&rig.rt.state)
    });
    // Keep polling even if the refused request was the last background wake.
    for _ in 0..20 {
        rig.rt.update(|s, _| s.wake_for_poll());
        rig.frames(1);
    }
    rig.settle();
    let received = rig.service().received();
    assert_eq!(
        received
            .iter()
            .filter(|r| r.op == watch && r.subscription)
            .count(),
        1
    );
    assert_eq!(
        received
            .iter()
            .filter(|r| r.op == read && !r.subscription)
            .count(),
        1
    );
}

/// An older Connected Devices asks the account service every 15 seconds for as
/// long as anybody watches, so Alfonso doesn't watch it from other pages.
#[test]
fn computer_add_watches_an_older_service_only_while_the_computers_are_in_sight() {
    for quiet in [false, true] {
        let mut rig = Rig::with_service();
        let epoch = rig.service().consumer.current_epoch();
        let watch = Op::CallosumComputerAddWatch.name();
        let read = Op::CallosumComputerAddRead.name();
        rig.rt.update(|s, _| {
            s.model.source = alfonso_core::model::Source::Live;
            capability(&mut s.data, epoch, true, quiet);
        });
        rig.until("the first read of the additions", |rig| {
            rig.service().received().iter().any(|r| r.op == read)
        });
        rig.settle();
        let watched = |rig: &Rig| {
            rig.service()
                .received()
                .iter()
                .any(|r| r.op == watch && r.subscription)
        };
        assert_eq!(watched(&rig), quiet, "quiet: {quiet}");
        rig.rt.update(|s, _| {
            // By itself: the stand-in may have told of no Fonso to show it for.
            crate::pane_outside(s, crate::views::Component::Computers);
            // The stand-in's own catalog, which has come since, names no module.
            capability(&mut s.data, epoch, true, quiet);
            s.wake_for_poll();
        });
        let panes = rig.rt.state.shown_panes(crate::state::FIRST);
        let computers = |(_, one): &(u64, _)| *one == crate::views::Component::Computers;
        assert!(panes.iter().any(computers), "{panes:?}");
        rig.until("the watch on the page Computers", |rig| watched(rig));
    }
}

#[test]
fn computer_add_keeps_the_disabled_button_and_rows_until_a_new_answer() {
    let mut rt = window_of((1140., 960.));
    rt.update(|s, _| {
        crate::live_computers_scene(s);
        capability(&mut s.data, 1, true, true);
        let row: add::Row = serde_json::from_value(json!({
            "request": "test-adding", "name": "Test Studio", "step": "approving",
            "network": {"kind": "same"}, "can_take_back": true
        }))
        .unwrap();
        answer(
            s,
            Some(add::Adds {
                offered: true,
                adds: vec![row],
            }),
        );
    });
    settle(&mut rt, 3);
    let find_button = |rt: &rune::Runtime<App>| {
        rt.elements().into_iter().find(|e| {
            !e.exiting
                && e.key
                    .as_deref()
                    .is_some_and(|key| key.ends_with("-add-computer"))
        })
    };
    let button = find_button(&rt).expect("the offer");
    let key = button.key.unwrap();
    let shows_row = |rt: &rune::Runtime<App>| {
        rt.elements()
            .iter()
            .any(|e| !e.exiting && e.label.as_deref() == Some("“Test Studio”, Adding…"))
    };
    assert!(!button.disabled && shows_row(&rt));
    let remove = |rt: &rune::Runtime<App>| {
        rt.elements()
            .into_iter()
            .find(|e| !e.exiting && e.key.as_deref() == Some("computer-add-remove-test-adding"))
            .expect("the provisional row's Remove button")
    };
    assert!(!remove(&rt).disabled);

    rt.update(|s, _| disconnected(&mut s.data));
    settle(&mut rt, 3);
    let stale = find_button(&rt).expect("the offer stays where it stood");
    assert!(stale.disabled && shows_row(&rt));
    assert!(remove(&rt).disabled);
    assert_eq!(stale.rect, button.rect);
    click(&mut rt, stale.rect);
    assert!(rt.state.windows.first().dialog.is_none());

    rt.update(|s, _| {
        capability(&mut s.data, 2, true, true);
        answer(s, None);
    });
    settle(&mut rt, 3);
    assert!(find_button(&rt).unwrap().disabled && shows_row(&rt));

    rt.update(|s, _| {
        answer(
            s,
            Some(add::Adds {
                offered: true,
                adds: Vec::new(),
            }),
        )
    });
    settle(&mut rt, 3);
    assert!(!find_button(&rt).unwrap().disabled && !shows_row(&rt));
    assert_eq!(rect_of(&rt, &key), Some(button.rect));

    rt.update(|s, _| {
        answer(
            s,
            Some(add::Adds {
                offered: false,
                adds: Vec::new(),
            }),
        )
    });
    settle(&mut rt, 3);
    assert!(find_button(&rt).is_none());
    rt.update(|s, _| {
        answer(
            s,
            Some(add::Adds {
                offered: true,
                adds: Vec::new(),
            }),
        )
    });
    settle(&mut rt, 3);
    assert!(find_button(&rt).is_some());
    rt.update(|s, _| capability(&mut s.data, 3, false, false));
    settle(&mut rt, 3);
    assert!(find_button(&rt).is_none());
}
