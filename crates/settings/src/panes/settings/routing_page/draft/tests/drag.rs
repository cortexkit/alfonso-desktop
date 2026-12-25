//! The two sliders: values that replace one another, presses that wait for
//! a drag, and a drag given up.

use super::*;

const SCALE: Slider = Slider::QualityScale;

fn free(plan: &str) -> Slider {
    Slider::KeepFree(plan.into())
}

#[test]
fn moves_while_one_request_is_out_send_only_the_last_value() {
    let mut rig = Rig::new();
    let drag = rig.draft.start_drag(SCALE).unwrap();
    assert!(rig.draft.drag_to(drag, 2200.into()));
    let sent = rig.asks(change_on("", &scale(Some(2200))));
    for step in 1..=10 {
        assert!(rig.draft.drag_to(drag, (2200 - step).into()));
    }
    rig.quiet();
    rig.answers(sent, page_with("a"));
    let sent = rig.asks(change_on("a", &scale(Some(2190))));
    // The reply came in the middle of the drag, which goes on.
    assert!(rig.draft.drag_to(drag, 2150.into()));
    rig.answers(sent, page_with("b"));
    let sent = rig.asks(change_on("b", &scale(Some(2150))));
    // The release settles the value it ends at, and only once.
    assert!(rig.draft.end_drag(drag, 2140.into()));
    rig.answers(sent, page_with("c"));
    let sent = rig.asks(change_on("c", &scale(Some(2140))));
    rig.answers(sent, page_with("d"));
    rig.quiet();
    assert!(!rig.draft.drag_to(drag, 2000.into()));
    assert!(!rig.draft.end_drag(drag, 2000.into()));
    rig.quiet();
}

#[test]
fn a_release_where_the_drag_already_stands_sends_nothing_more() {
    let mut rig = Rig::new();
    let drag = rig.draft.start_drag(free("anthropic")).unwrap();
    // The sample keeps 30 percent free, so nothing changed yet.
    assert!(!rig.draft.drag_to(drag, 30.into()));
    assert!(rig.draft.drag_to(drag, 40.into()));
    let sent = rig.asks(change_on("", &keep_free("anthropic", 40)));
    assert!(rig.draft.end_drag(drag, 40.into()));
    rig.answers(sent, page_with("a"));
    rig.quiet();
}

#[test]
fn a_key_replaces_a_waiting_key_and_nothing_else() {
    let mut rig = Rig::new();
    rig.press(&speed());
    let sent = rig.asks(change_on("", &speed()));
    rig.key(&scale(Some(2299)));
    rig.press(&never());
    // Two keys: the later one, at the place of the first.
    rig.key(&scale(Some(2298)));
    // Pressing a model's mark on the scale sets a value of its own. It
    // replaces no key's value, and the next key's value doesn't replace it.
    rig.press(&scale(Some(1970)));
    rig.key(&scale(Some(1971)));
    assert_eq!(
        rig.draft.pending(&Control::QualityScale),
        Some(&scale(Some(1971)))
    );
    // Another plan's slider is another control.
    rig.key(&keep_free("openai", 5));
    rig.key(&keep_free("xai", 5));
    let mut last = sent;
    for (letters, change) in [
        ("a", scale(Some(2298))),
        ("ab", never()),
        ("abc", scale(Some(1970))),
        ("abcd", scale(Some(1971))),
        ("abcde", keep_free("openai", 5)),
        ("abcdef", keep_free("xai", 5)),
    ] {
        rig.answers(last, page_with(letters));
        last = rig.asks(change_on(letters, &change));
    }
}

#[test]
fn a_value_settled_before_a_drag_keeps_its_place() {
    let mut rig = Rig::new();
    rig.press(&speed());
    let sent = rig.asks(change_on("", &speed()));
    rig.key(&scale(Some(2000)));
    let drag = rig.draft.start_drag(SCALE).unwrap();
    assert!(rig.draft.drag_to(drag, 1900.into()));
    assert!(rig.draft.drag_to(drag, 1800.into()));
    // A key in another window comes after the drag, and doesn't take the
    // place of the key before it.
    rig.key(&scale(Some(2100)));
    rig.answers(sent, page_with("a"));
    let sent = rig.asks(change_on("a", &scale(Some(2000))));
    rig.answers(sent, page_with("ab"));
    let sent = rig.asks(change_on("ab", &scale(Some(1800))));
    rig.answers(sent, page_with("ac"));
    rig.quiet();
    rig.draft.end_drag(drag, 1800.into());
    rig.asks(change_on("ac", &scale(Some(2100))));
}

#[test]
fn a_key_during_a_drag_that_asked_nothing_leaves_the_key_before_it() {
    let mut rig = Rig::new();
    rig.press(&speed());
    let sent = rig.asks(change_on("", &speed()));
    rig.key(&scale(Some(2000)));
    let drag = rig.draft.start_drag(SCALE).unwrap();
    rig.key(&scale(Some(2001)));
    rig.answers(sent, page_with("a"));
    let sent = rig.asks(change_on("a", &scale(Some(2000))));
    rig.answers(sent, page_with("ab"));
    rig.quiet();
    rig.draft.undo_drag(drag);
    rig.asks(change_on("ab", &scale(Some(2001))));
}

#[test]
fn presses_in_other_windows_wait_until_the_drag_ends() {
    let mut rig = Rig::new();
    let drag = rig.draft.start_drag(SCALE).unwrap();
    // Even when nothing is out and the drag has asked for nothing.
    rig.press(&never());
    rig.quiet();
    assert!(rig.draft.drag_to(drag, 2000.into()));
    let sent = rig.asks(change_on("", &scale(Some(2000))));
    assert!(rig.draft.drag_to(drag, 1900.into()));
    rig.answers(sent, page_with("a"));
    // The drag's value passes the press that waits for its end.
    let sent = rig.asks(change_on("a", &scale(Some(1900))));
    rig.answers(sent, page_with("b"));
    rig.quiet();
    assert!(rig.draft.end_drag(drag, 1850.into()));
    let sent = rig.asks(change_on("b", &scale(Some(1850))));
    rig.answers(sent, page_with("c"));
    rig.asks(change_on("c", &never()));
}

#[test]
fn a_drag_given_up_before_a_value_went_out_sends_nothing() {
    let mut rig = Rig::new();
    let drag = rig.draft.start_drag(SCALE).unwrap();
    assert!(rig.draft.undo_drag(drag));
    rig.quiet();
    // Behind a request that is out: only what was settled before goes.
    rig.press(&speed());
    let sent = rig.asks(change_on("", &speed()));
    rig.key(&scale(Some(2000)));
    let drag = rig.draft.start_drag(SCALE).unwrap();
    assert!(rig.draft.drag_to(drag, 1900.into()));
    assert!(rig.draft.undo_drag(drag));
    assert_eq!(
        rig.draft.pending(&Control::QualityScale),
        Some(&scale(Some(2000)))
    );
    rig.answers(sent, page_with("a"));
    let sent = rig.asks(change_on("a", &scale(Some(2000))));
    rig.answers(sent, page_with("ab"));
    rig.quiet();
}

#[test]
fn a_drag_given_up_after_a_value_went_out_takes_back_exactly_the_drag() {
    // An inherited percentage, and a scale that follows the strongest
    // model: neither can be put back by sending the value it had.
    for (slider, value, before) in [
        (
            free("openai"),
            keep_free("openai", 40),
            keep_free("openai", 0),
        ),
        (SCALE, scale(Some(40 + 1500)), scale(None)),
    ] {
        let number: u32 = if slider == SCALE { 1540 } else { 40 };
        // While the first value is out, with a second one queued.
        let mut rig = Rig::new();
        let drag = rig.draft.start_drag(slider.clone()).unwrap();
        assert!(rig.draft.drag_to(drag, number.into()));
        let sent = rig.asks(change_on("", &value));
        assert!(rig.draft.drag_to(drag, (number + 1).into()));
        rig.press(&never());
        assert!(rig.draft.undo_drag(drag));
        assert_eq!(rig.draft.pending(&Control::of(&value)), Some(&before));
        rig.quiet();
        rig.answers(sent, page_with("a"));
        let sent = rig.asks(draft_of(""));
        assert!(rig.draft.holds_change());
        rig.answers(sent, page_with(""));
        assert_eq!(rig.draft.pending(&Control::of(&value)), None);
        rig.asks(change_on("", &never()));

        // After its reply, the page from before goes out at once.
        let mut rig = Rig::new();
        let drag = rig.draft.start_drag(slider).unwrap();
        assert!(rig.draft.drag_to(drag, number.into()));
        let sent = rig.asks(change_on("", &value));
        rig.answers(sent, page_with("a"));
        assert!(rig.draft.undo_drag(drag));
        let sent = rig.asks(draft_of(""));
        rig.answers(sent, page_with(""));
        rig.quiet();
        assert!(!rig.draft.holds_change());
    }
}

#[test]
fn a_drag_given_up_keeps_what_was_settled_before_it() {
    let mut rig = Rig::changed();
    rig.key(&scale(Some(2000)));
    let sent = rig.asks(change_on("a", &scale(Some(2000))));
    let drag = rig.draft.start_drag(SCALE).unwrap();
    assert!(rig.draft.drag_to(drag, 1900.into()));
    rig.answers(sent, page_with("ab"));
    let sent = rig.asks(change_on("ab", &scale(Some(1900))));
    assert!(rig.draft.drag_to(drag, 1800.into()));
    rig.answers(sent, page_with("ac"));
    let sent = rig.asks(change_on("ac", &scale(Some(1800))));
    assert!(rig.draft.undo_drag(drag));
    rig.answers(sent, page_with("ad"));
    // Not the edits before its last value: those before its first one.
    let sent = rig.asks(draft_of("ab"));
    rig.answers(sent, page_with("ab"));
    rig.quiet();
}

#[test]
fn one_drag_at_a_time_and_none_on_a_slider_that_is_off() {
    let mut rig = Rig::new();
    // A plan billed for each call has no such slider.
    assert_eq!(rig.draft.start_drag(free("openai-platform")), None);
    let drag = rig.draft.start_drag(SCALE).unwrap();
    assert_eq!(rig.draft.start_drag(free("openai")), None);
    assert!(rig.draft.undo_drag(drag));
    let drag = rig.draft.start_drag(free("openai")).unwrap();
    // A value beyond the limits is no value.
    assert!(!rig.draft.drag_to(drag, 101.into()));
    // The slider is locked in the middle of the drag.
    assert!(rig.draft.drag_to(drag, 10.into()));
    let sent = rig.asks(change_on("", &keep_free("openai", 10)));
    assert!(rig.draft.drag_to(drag, 20.into()));
    let locked = at_plan("openai", "/keep_free_percent/locked");
    let reply = with(page_with("a"), &[(&locked, json!("set_for_all_computers"))]);
    rig.answers(sent, reply);
    assert!(!rig.draft.drag_to(drag, 25.into()));
    rig.quiet();
    assert_eq!(rig.draft.unused(), Some(Unused::SettingsChanged));
    // Giving it up still takes back the value that did go.
    assert!(rig.draft.undo_drag(drag));
    rig.asks(draft_of(""));
}

#[test]
fn a_refused_value_does_not_end_the_drag() {
    let mut rig = Rig::new();
    let drag = rig.draft.start_drag(SCALE).unwrap();
    assert!(rig.draft.drag_to(drag, 2000.into()));
    let sent = rig.asks(change_on("", &scale(Some(2000))));
    rig.fails(sent, Failure::InvalidChange(None));
    assert!(rig.draft.refusal(&Control::QualityScale).is_some());
    assert!(rig.draft.drag_to(drag, 1900.into()));
    assert_eq!(rig.draft.refusal(&Control::QualityScale), None);
    rig.asks(change_on("", &scale(Some(1900))));
}
