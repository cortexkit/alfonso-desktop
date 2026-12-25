use super::*;
use crate::source::screen_reader::Recorder;
use alfonso_core::{gate::Press, wire::Link};
use subc_client_rs::AppConfirmScreenReaderOutcome as Outcome;

fn ready() -> (Runtime<App>, u64) {
    let (mut rt, pane) = room_window(Answer::Taken);
    rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 2,
            ready: 2,
        };
        s.data.sign_ins_transport_epoch = Some(8);
        s.screen_reader.recorded = Some(Recorder::new(8));
    });
    write(&mut rt, pane, "Private words for the room");
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (rt, pane)
}

fn check(rt: &mut Runtime<App>, button: bool) {
    if button {
        assert!(rt.accessibility_action("room-send", rune::accesskit::Action::Click, None));
        rt.frame(0.);
    } else {
        crate::screen_tests::press_return(rt, false);
    }
    assert!(sent(rt).is_empty());
    assert!(crate::gate::take_attempted().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(draft(rt, ROOM), "Private words for the room");
    let recorded = rt.state.screen_reader.recorded.as_ref().unwrap();
    assert!(recorded.admitted.is_empty());
    assert_eq!(recorded.asks.len(), 1);
    assert_eq!(
        recorded.asks[0].summary,
        "Post the message to the selected room"
    );
    assert!(!recorded.asks[0].reuse);
}

fn confirm(rt: &mut Runtime<App>) -> bool {
    let now = crate::gate::now(&rt.state);
    let answered = rt.state.screen_reader.recorded.as_mut().unwrap().asks[0]
        .answer(Outcome::Confirmed { window_ms: 0 }, now);
    settle(rt, 4);
    answered
}

#[test]
fn a_checked_room_post_needs_its_own_answer_before_admission() {
    for button in [true, false] {
        let (mut rt, _) = ready();
        check(&mut rt, button);
        assert!(confirm(&mut rt));
        assert_eq!(sent(&rt).len(), 1);
        let (op, value) = &sent(&rt)[0];
        assert_eq!(*op, Op::CoreRoomPost);
        assert_eq!(value["params"]["roomId"], ROOM);
        assert_eq!(value["params"]["text"], "Private words for the room");
        assert_eq!(
            crate::gate::take_authorized(),
            [posting::post(ROOM, "Private words for the room")]
        );
        assert_eq!(
            rt.state.screen_reader.recorded.as_ref().unwrap().admitted,
            [Press::Assistive]
        );
        assert!(draft(&rt, ROOM).is_empty());
    }
}

#[test]
fn a_confirmation_arriving_during_a_paste_cannot_send_the_words_alone() {
    let (mut rt, pane) = ready();
    let _cache = screenshots::Cache::new(&mut rt);
    check(&mut rt, true);
    // Take the device reply before the window can consume the saved path,
    // even if the image has already reached disk.
    rt.update(move |s, tx| {
        let content = rune::ClipboardContent::new("").with_image(screenshots::image());
        assert!(send::paste(s, pane, ROOM, None, &content, tx));
        assert!(s.windows.first().panes.room_posts.paste.is_some());
        let now = crate::gate::now(s);
        assert!(
            s.screen_reader.recorded.as_mut().unwrap().asks[0]
                .answer(Outcome::Confirmed { window_ms: 0 }, now)
        );
        crate::source::screen_reader::poll(s, tx);
    });
    assert!(
        sent(&rt).is_empty(),
        "the old confirmation sent the text without its picture"
    );
    assert!(crate::gate::take_authorized().is_empty());
    screenshots::wait_for(&mut rt, |rt| draft(rt, ROOM).contains(".png"));
    let ready = draft(&rt, ROOM);
    assert!(ready.starts_with("Private words for the room"));
    assert!(sent(&rt).is_empty());
    enter(&mut rt);
    assert_eq!(sent(&rt).len(), 1);
    assert_eq!(sent(&rt)[0].1["params"]["text"], ready.trim());
}

#[test]
fn a_failed_paste_does_not_restore_the_previous_post_confirmation() {
    let (mut rt, pane) = ready();
    check(&mut rt, true);
    rt.update(move |s, tx| {
        // The test window has no cache, so the paste fails before saving.
        assert!(s.windows.first().panes.room_posts.paste_cache.is_none());
        let content = rune::ClipboardContent::new("").with_image(screenshots::image());
        assert!(send::paste(s, pane, ROOM, None, &content, tx));
        assert!(s.windows.first().page_toast.is_some());
        assert!(s.windows.first().panes.room_posts.paste.is_none());
    });
    confirm(&mut rt);
    assert!(sent(&rt).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(draft(&rt, ROOM), "Private words for the room");
    enter(&mut rt);
    assert_eq!(sent(&rt).len(), 1);
    assert_eq!(
        sent(&rt)[0].1["params"]["text"],
        "Private words for the room"
    );
}

#[test]
fn even_a_restored_draft_cannot_spend_an_earlier_post_check() {
    let (mut rt, _) = ready();
    check(&mut rt, true);
    rt.update(|s, _| {
        send::edit(s, ROOM, TextEdit::clear);
        send::edit(s, ROOM, |edit| edit.insert("Private words for the room"));
    });
    confirm(&mut rt);
    assert!(sent(&rt).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(draft(&rt, ROOM), "Private words for the room");
    enter(&mut rt);
    assert_eq!(sent(&rt).len(), 1);
}

#[test]
fn a_changed_urgency_cancels_the_check_even_when_changed_back() {
    let (mut rt, pane) = ready();
    write(&mut rt, pane, " @all");
    rt.update(move |s, _| send::flip_urgent(s, crate::state::FIRST, pane));
    settle(&mut rt, 2);
    assert!(rt.accessibility_action("room-send", rune::accesskit::Action::Click, None));
    rt.frame(0.);
    let asks = &rt.state.screen_reader.recorded.as_ref().unwrap().asks;
    assert_eq!(asks.len(), 1);
    assert_eq!(
        asks[0].summary,
        "Post the urgent message to the selected room"
    );
    assert!(!asks[0].reuse);
    rt.update(move |s, _| {
        send::flip_urgent(s, crate::state::FIRST, pane);
        send::flip_urgent(s, crate::state::FIRST, pane);
    });
    confirm(&mut rt);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(sent(&rt).is_empty());
    let button = rect_of(&rt, "room-send").unwrap();
    click(&mut rt, button);
    assert_eq!(sent(&rt).len(), 1);
    assert_eq!(sent(&rt)[0].1["params"]["urgent"], true);
}

#[test]
fn a_checked_room_post_ignores_unrelated_activity_but_not_changed_membership() {
    for changed in [false, true] {
        let (mut rt, _) = ready();
        check(&mut rt, true);
        rt.update(move |s, _| {
            let room = s.data.rooms.rows.get_mut(ROOM).unwrap();
            room.head_seq += 1;
            if changed {
                room.can_post = false;
            }
        });
        confirm(&mut rt);
        assert_eq!(sent(&rt).len(), usize::from(!changed));
        assert_eq!(crate::gate::take_authorized().len(), usize::from(!changed));
        assert_eq!(draft(&rt, ROOM).is_empty(), !changed);
    }
}
