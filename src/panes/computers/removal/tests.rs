use super::*;
use crate::screen_tests::{labelled, settle, top_of, window_of};
use rune::{Key, KeyEvent, Mods, Runtime};

fn window() -> Runtime<App> {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| scenes::page(s, "Anna’s laptop"));
    rt.update(|s, _| scenes::open_row(s, scenes::LAPTOP));
    rt.window_focus(true);
    rt.update(|s, _| {
        let now = crate::gate::now(s);
        *s.windows.first_mut().gate = alfonso_core::gate::Gate::settled(now);
    });
    settle(&mut rt, 3);
    rt
}

fn press_key(rt: &mut Runtime<App>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    settle(rt, 2);
}

#[test]
fn todays_catalog_does_not_show_removal_even_in_an_open_row() {
    let mut rt = window();
    rt.update(|s, _| source::offer(&mut s.data, None));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Anna’s laptop").is_some());
    assert!(labelled(&rt, rules::REMOVE).is_none());
    assert!(top_of(&rt, words::ROW_NOTE).is_none());
    rt.update(|s, _| source::offer(&mut s.data, Some(1)));
    settle(&mut rt, 3);
    assert!(labelled(&rt, rules::REMOVE).is_some());
}

#[test]
fn keyboard_opens_the_removal_and_gets_back_to_the_row_at_the_end() {
    let mut rt = window();
    let pane = rt
        .state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Computers)
        .unwrap()
        .0;
    let key = format!("computers-{pane}-remove-{}", scenes::LAPTOP);
    rt.update(|_, tx| tx.focus(super::super::pane_key(pane), false));
    settle(&mut rt, 2);
    press_key(&mut rt, Key::Text(rules::KEY.into()));
    assert!(top_of(&rt, "Remove Anna’s laptop from your account?").is_some());
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.focused && el.key.as_deref() == Some(CANCEL))
    );
    press_key(&mut rt, Key::Escape);
    rt.update(|s, tx| {
        scenes::hold(s, "unconfirmed", "Anna’s laptop");
        tx.focus(super::super::pane_key(pane), false);
    });
    press_key(&mut rt, Key::Text(rules::KEY.into()));
    assert!(top_of(&rt, "It isn’t known whether Anna’s laptop was removed").is_some());
    press_key(&mut rt, Key::Escape);
    assert!(opened(&rt.state, rt.state.windows.first_id()).is_none());
    assert!(
        rt.elements()
            .iter()
            .any(|el| el.focused && el.key.as_deref() == Some(&key))
    );
}

#[test]
fn the_review_remains_visible_and_can_still_be_cancelled_after_the_offer_goes_away() {
    let mut rt = window();
    rt.update(|s, _| {
        s.windows.first_mut().gate.look_only();
        scenes::step(s, "review_paired_with_links", false, "Anna’s laptop");
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Remove Anna’s laptop?").is_some());
    let shown = opened(&rt.state, rt.state.windows.first_id()).unwrap();
    assert!(matches!(
        movement(&rt.state, shown, Action::Confirm),
        Some(Move::Confirm(_))
    ));
    rt.update(|s, _| source::offer(&mut s.data, None));
    settle(&mut rt, 3);
    assert!(top_of(&rt, "Remove Anna’s laptop?").is_some());
    let shown = opened(&rt.state, rt.state.windows.first_id()).unwrap();
    assert!(matches!(
        movement(&rt.state, shown, Action::Keep),
        Some(Move::Cancel(_))
    ));
    assert!(movement(&rt.state, shown, Action::Confirm).is_none());
}

#[test]
fn removal_backup_answer_is_chosen_only_when_question_opens() {
    let mut rt = window();
    let pane = rt
        .state
        .shown_panes(rt.state.windows.first_id())
        .into_iter()
        .find(|(_, component)| *component == crate::views::Component::Computers)
        .unwrap()
        .0;
    rt.update(|_, tx| tx.focus(super::super::pane_key(pane), false));
    press_key(&mut rt, Key::Text(rules::KEY.into()));
    let button = |rt: &Runtime<App>| {
        rt.elements()
            .iter()
            .find(|el| el.key.as_deref() == Some(START))
            .unwrap()
            .rect
    };
    let before = button(&rt);
    let computer = serde_json::from_value(serde_json::json!({
        "computer": "backup-entry", "thisComputer": false,
        "fingerprint": scenes::LAPTOP, "leavesWithAccount": true
    }))
    .unwrap();
    rt.update(|s, _| {
        crate::source::backup::deliver_for_test(
            s,
            crate::source::backup::Event::Computers(Ok(alfonso_core::wire::backup::Page {
                items: vec![computer],
                next: None,
            })),
        );
        crate::source::backup::poll(s, Default::default(), 0.);
    });
    let mut arrived = false;
    for _ in 0..60 {
        rt.frame(1. / 60.);
        if rt.state.data.backup.computers.is_some() {
            assert_eq!(button(&rt), before);
            assert!(top_of(&rt, "Its place in your cloud backup").is_none());
            arrived = true;
            break;
        }
    }
    assert!(arrived, "backup answer was not drawn");
    press_key(&mut rt, Key::Escape);
    rt.update(|_, tx| tx.focus(super::super::pane_key(pane), false));
    press_key(&mut rt, Key::Text(rules::KEY.into()));
    assert!(top_of(&rt, "Its place in your cloud backup").is_some());
    let before_failure = button(&rt);
    rt.update(|s, _| {
        crate::source::backup::deliver_for_test(
            s,
            crate::source::backup::Event::Computers(Err(
                alfonso_core::wire::backup::Failure::Unreadable,
            )),
        );
        crate::source::backup::poll(s, Default::default(), 0.);
    });
    for _ in 0..60 {
        rt.frame(1. / 60.);
        if rt.state.data.backup.computers_failed {
            assert!(rt.state.data.backup.computers.is_some());
            assert_eq!(button(&rt), before_failure);
            assert!(top_of(&rt, "Its place in your cloud backup").is_some());
            arrived = false;
            break;
        }
    }
    assert!(!arrived, "backup failure was not applied");
    press_key(&mut rt, Key::Escape);
    rt.update(|_, tx| tx.focus(super::super::pane_key(pane), false));
    press_key(&mut rt, Key::Text(rules::KEY.into()));
    assert!(top_of(&rt, "Its place in your cloud backup").is_none());
}

#[test]
fn removal_backup_list_is_read_once_while_computers_is_shown() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let mut rt = window();
    let count = Arc::new(AtomicUsize::new(0));
    let calls = count.clone();
    rt.update(|s, _| {
        crate::source::backup::stand_in(
            s,
            Arc::new(move |op, _| {
                assert_eq!(op, alfonso_core::wire::Op::BackupComputers);
                calls.fetch_add(1, Ordering::SeqCst);
                Ok(br#"{"result":{"items":[]}}"#.to_vec())
            }),
        );
        s.wake_for_poll();
    });
    for _ in 0..60 {
        rt.frame(1. / 60.);
        if count.load(Ordering::SeqCst) != 0 {
            break;
        }
    }
    assert_eq!(count.load(Ordering::SeqCst), 1);
    rt.update(|s, _| {
        crate::source::backup::poll(s, Default::default(), 0.);
    });
    settle(&mut rt, 3);
    assert!(rt.state.data.backup.computers.is_some());
    assert_eq!(count.load(Ordering::SeqCst), 1);
}
