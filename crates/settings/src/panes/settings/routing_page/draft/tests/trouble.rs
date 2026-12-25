//! What goes wrong: settings changed elsewhere, replies that fail or never
//! come, a discard, and the refreshes around them.

use super::*;

/// What a request that failed can be told, other than that the settings
/// changed or that the change can't be made.
fn failures() -> [Failure; 3] {
    [
        Failure::Unreachable,
        Failure::Refused("busy".into()),
        page_reply(b"{}").unwrap_err(),
    ]
}

/// Everything is off, and nothing goes out, whatever would ask for it.
fn asks_nothing(rig: &mut Rig) {
    assert!(!rig.live());
    assert!(rig.draft.hold(&never()).is_err());
    assert_eq!(rig.draft.start_drag(Slider::QualityScale), None);
    assert_eq!(rig.draft.begin_save(), None);
    rig.draft.read_again();
    rig.draft.shown_in(2);
    rig.later(120);
    rig.quiet();
}

#[test]
fn settings_changed_without_a_draft_reads_the_page_again() {
    let mut rig = Rig::new();
    rig.press(&never());
    rig.press(&speed());
    let sent = rig.asks(change_on("", &never()));
    rig.fails(sent, moved());
    assert_eq!(rig.draft.unused(), Some(Unused::SettingsChanged));
    assert_eq!(rig.draft.pending(&Control::of(&speed())), None);
    assert!(!rig.draft.holds_change());
    // Once, and also if that read fails.
    let read = rig.asks(json!({}));
    rig.fails(read, Failure::Unreachable);
    rig.quiet();
    assert!(rig.live());
    // A read of the saved page starts from no settings, so a refusal that
    // they changed is a failed read, and never asks for another.
    rig.draft.read_again();
    let read = rig.asks(json!({}));
    rig.fails(read, moved());
    rig.quiet();
}

#[test]
fn settings_changed_with_a_draft_makes_it_stale_whichever_request_says_so() {
    type Asks = (&'static str, fn(&mut Rig) -> RequestId);
    let asks: [Asks; 4] = [
        ("a change", |rig| {
            rig.press(&never());
            rig.press(&speed());
            rig.asks(change_on("a", &never()))
        }),
        ("a drag given up", |rig| {
            let drag = rig.draft.start_drag(Slider::QualityScale).unwrap();
            rig.draft.drag_to(drag, 2000.into());
            let sent = rig.asks(change_on("a", &scale(Some(2000))));
            rig.answers(sent, page_with("ab"));
            rig.draft.undo_drag(drag);
            rig.asks(draft_of("a"))
        }),
        ("a refresh", |rig| {
            rig.draft.read_again();
            let sent = rig.asks(draft_of("a"));
            rig.press(&never());
            sent
        }),
        ("the draft asked again", |rig| {
            rig.draft.link_changed(true);
            rig.asks(draft_of("a"))
        }),
    ];
    for (name, ask) in asks {
        let mut rig = Rig::changed();
        let sent = ask(&mut rig);
        let shown = rig.shown();
        rig.fails(sent, moved());
        assert_eq!(rig.draft.off(), Some(Off::Stale), "{name}");
        assert_eq!(rig.draft.unused(), None);
        // The draft stays as it was, and only a discard is left.
        assert_eq!(rig.shown(), shown);
        assert!(rig.draft.holds_change() && rig.draft.can_discard());
        assert_eq!(rig.draft.pending(&Control::of(&never())), None);
        asks_nothing(&mut rig);
        assert!(rig.draft.discard());
        assert_eq!(rig.draft.off(), Some(Off::Reading));
        assert!(!rig.draft.holds_change());
        // Its failure is shown, and tried again by the person.
        let read = rig.asks(json!({}));
        rig.fails(read, Failure::Unreachable);
        assert_eq!(rig.draft.off(), Some(Off::ReadFailed(read)));
        assert!(!rig.live());
        assert_eq!(rig.draft.draft(), None);
        assert!(rig.draft.try_again(read));
        let read = rig.asks(json!({}));
        let newer = with(page_with(""), &[("/base", newer_base())]);
        rig.answers(read, newer);
        assert!(rig.live() && rig.draft.off().is_none());
    }
}

#[test]
fn a_failed_change_pauses_the_queue_until_it_is_tried_again() {
    for failure in failures() {
        let mut rig = Rig::new();
        rig.press(&never());
        rig.press(&speed());
        let sent = rig.asks(change_on("", &never()));
        rig.fails(sent, failure);
        assert_eq!(rig.draft.off(), Some(Off::Failed(sent)));
        assert!(rig.draft.holds_change() && rig.draft.can_discard());
        // Both still show what was asked for.
        for press in [never(), speed()] {
            assert_eq!(rig.draft.pending(&Control::of(&press)), Some(&press));
        }
        asks_nothing(&mut rig);
        assert!(rig.draft.try_again(sent));
        let again = rig.asks(change_on("", &never()));
        assert!(again != sent && !rig.draft.try_again(sent));
        // A press now waits behind the ones that were there.
        rig.press(&below_bar());
        rig.answers(again, page_with("a"));
        let sent = rig.asks(change_on("a", &speed()));
        rig.answers(sent, page_with("ab"));
        rig.asks(change_on("ab", &below_bar()));
    }
}

#[test]
fn a_failed_undo_and_a_draft_asked_again_can_be_tried_again() {
    let mut rig = Rig::changed();
    let drag = rig.draft.start_drag(Slider::QualityScale).unwrap();
    rig.draft.drag_to(drag, 2000.into());
    let sent = rig.asks(change_on("a", &scale(Some(2000))));
    rig.answers(sent, page_with("ab"));
    rig.press(&never());
    rig.draft.undo_drag(drag);
    let undo = rig.asks(draft_of("a"));
    rig.fails(undo, Failure::Unreachable);
    assert_eq!(rig.draft.off(), Some(Off::Failed(undo)));
    asks_nothing(&mut rig);
    assert!(rig.draft.try_again(undo));
    let undo = rig.asks(draft_of("a"));
    rig.answers(undo, page_with("a"));
    rig.asks(change_on("a", &never()));

    let mut rig = Rig::changed();
    rig.draft.link_changed(true);
    let sent = rig.asks(draft_of("a"));
    assert_eq!(rig.draft.off(), Some(Off::AskingAgain));
    rig.fails(sent, Failure::Unreachable);
    assert_eq!(rig.draft.off(), Some(Off::Failed(sent)));
    asks_nothing(&mut rig);
    assert!(rig.draft.try_again(sent));
    let sent = rig.asks(draft_of("a"));
    // Controls stay off until this reply.
    assert_eq!(rig.draft.off(), Some(Off::AskingAgain));
    rig.answers(sent, page_with("a"));
    assert!(rig.live());
}

#[test]
fn a_drag_given_up_after_its_value_failed_is_still_taken_back() {
    let mut rig = Rig::new();
    let drag = rig.draft.start_drag(Slider::QualityScale).unwrap();
    rig.draft.drag_to(drag, 2000.into());
    let sent = rig.asks(change_on("", &scale(Some(2000))));
    rig.draft.drag_to(drag, 1900.into());
    rig.fails(sent, Failure::Unreachable);
    // The drag takes no more values after a failure.
    assert!(!rig.draft.drag_to(drag, 1800.into()));
    assert!(rig.draft.undo_drag(drag));
    assert!(rig.draft.try_again(sent));
    let sent = rig.asks(change_on("", &scale(Some(2000))));
    rig.answers(sent, page_with("a"));
    let undo = rig.asks(draft_of(""));
    rig.answers(undo, page_with(""));
    rig.quiet();
}

#[test]
fn a_page_on_other_settings_is_no_answer_to_a_draft() {
    let mut rig = Rig::changed();
    rig.press(&never());
    let sent = rig.asks(change_on("a", &never()));
    let newer = with(page_with("ab"), &[("/base", newer_base())]);
    rig.answers(sent, newer.clone());
    assert_eq!(rig.draft.off(), Some(Off::Failed(sent)));
    assert_eq!(rig.shown(), edits("a"));
    // Nor is it an answer to a refresh: the good page stays, and its
    // controls stay live.
    let mut rig = Rig::changed();
    rig.draft.read_again();
    let sent = rig.asks(draft_of("a"));
    rig.answers(sent, newer);
    assert!(rig.live());
    assert_eq!(rig.shown(), edits("a"));
}

#[test]
fn a_discard_shows_the_saved_page_without_asking() {
    let mut rig = Rig::changed();
    assert!(rig.draft.discard());
    assert_eq!(rig.shown(), json!([]));
    assert!(!rig.draft.holds_change() && rig.live());
    rig.quiet();
    assert!(!rig.draft.discard());
}

#[test]
fn a_discard_ends_a_request_still_out_and_the_queue() {
    let mut rig = Rig::new();
    rig.press(&never());
    rig.press(&speed());
    let sent = rig.asks(change_on("", &never()));
    assert!(rig.draft.discard());
    rig.quiet();
    let page = rig.draft.page().cloned();
    // Its late reply changes nothing, whatever it is.
    let late = [
        Ok(decoded(&page_with("a"))),
        Err(moved()),
        Err(Failure::Unreachable),
    ];
    for late in late {
        assert!(!rig.draft.answered(sent, late));
    }
    assert_eq!(rig.draft.page(), page.as_ref());
    assert!(rig.live() && !rig.draft.holds_change());
    rig.quiet();
}

#[test]
fn a_discard_ends_a_failure_and_its_try_again() {
    let mut rig = Rig::new();
    rig.press(&never());
    let sent = rig.asks(change_on("", &never()));
    rig.fails(sent, Failure::Unreachable);
    assert!(rig.draft.discard());
    assert!(!rig.draft.try_again(sent));
    assert!(rig.live());
    rig.quiet();
}

#[test]
fn a_discard_reads_the_page_when_the_saved_one_held_may_be_old() {
    // The list of models was withdrawn since, on the same settings and
    // under the same id.
    let mut rig = Rig::changed();
    rig.draft.read_again();
    let refresh = rig.asks(draft_of("a"));
    let withdrawn = with(page_with("a"), &[("/catalog/state", json!("withdrawn"))]);
    rig.answers(refresh, withdrawn);
    assert!(rig.draft.discard());
    assert_eq!(rig.draft.off(), Some(Off::Reading));
    let read = rig.asks(json!({}));
    rig.answers(read, sample(PAGE_WITHDRAWN));
    assert_eq!(rig.draft.off(), None);

    // The saved page came over a connection that is gone.
    let mut rig = Rig::changed();
    rig.draft.link_changed(true);
    let sent = rig.asks(draft_of("a"));
    rig.answers(sent, page_with("a"));
    assert!(rig.draft.discard());
    assert_eq!(rig.draft.off(), Some(Off::Reading));
    rig.asks(json!({}));
}

#[test]
fn a_refresh_a_discard_dropped_is_still_made() {
    let mut rig = Rig::changed();
    rig.draft.read_again();
    rig.asks(draft_of("a"));
    assert!(rig.draft.discard());
    // The saved page stands at once, and is read again behind it.
    assert!(rig.live());
    rig.asks(json!({}));
}

#[test]
fn a_page_in_sight_is_read_again_once_a_minute() {
    let mut rig = Rig::new();
    rig.later(59);
    rig.quiet();
    rig.later(1);
    let refresh = rig.asks(json!({}));
    rig.answers(refresh, page_with(""));
    rig.later(59);
    rig.quiet();
    // No window shows it.
    rig.draft.shown_in(0);
    rig.later(600);
    rig.draft.read_again();
    rig.quiet();
    // It comes into sight, in one window and then in a second one.
    assert!(rig.draft.shown_in(1));
    let refresh = rig.asks(json!({}));
    rig.answers(refresh, page_with(""));
    assert!(!rig.draft.shown_in(1));
    rig.quiet();
    assert!(rig.draft.shown_in(2));
    let refresh = rig.asks(json!({}));
    rig.answers(refresh, page_with(""));
    assert!(!rig.draft.shown_in(1));
    rig.quiet();
}

#[test]
fn a_refresh_with_a_draft_sends_the_draft_and_its_failure_changes_nothing() {
    let mut rig = Rig::changed();
    for failure in failures() {
        rig.draft.read_again();
        let refresh = rig.asks(draft_of("a"));
        rig.fails(refresh, failure);
        assert_eq!(rig.draft.off(), None);
        assert_eq!(rig.shown(), edits("a"));
        assert!(rig.live() && rig.draft.settled());
        // The next one is a minute later, unless something reports before.
        rig.quiet();
    }
    rig.later(60);
    rig.asks(draft_of("a"));
}

#[test]
fn a_refresh_never_runs_beside_anything_else() {
    // A request out.
    let mut rig = Rig::new();
    rig.press(&never());
    let sent = rig.asks(change_on("", &never()));
    rig.draft.read_again();
    rig.later(120);
    rig.quiet();
    rig.answers(sent, page_with("a"));
    let refresh = rig.asks(draft_of("a"));
    rig.answers(refresh, page_with("a"));
    // A drag, also while none of its values is out.
    let drag = rig.draft.start_drag(Slider::QualityScale).unwrap();
    rig.draft.read_again();
    rig.quiet();
    rig.draft.undo_drag(drag);
    let refresh = rig.asks(draft_of("a"));
    rig.answers(refresh, page_with("a"));
    // A save.
    assert!(rig.draft.begin_save().is_some());
    rig.draft.read_again();
    rig.later(120);
    rig.quiet();
    assert!(rig.draft.end_save(SaveEnd::Kept));
    rig.asks(draft_of("a"));
}

#[test]
fn a_failed_first_read_offers_try_again() {
    let mut rig = Rig::unread();
    assert_eq!(rig.draft.off(), Some(Off::Reading));
    let read = rig.asks(json!({}));
    rig.fails(read, Failure::Unreachable);
    assert_eq!(rig.draft.off(), Some(Off::ReadFailed(read)));
    assert!(!rig.draft.holds_change());
    rig.quiet();
    assert!(rig.draft.try_again(read));
    assert_eq!(rig.draft.off(), Some(Off::Reading));
    let again = rig.asks(json!({}));
    assert!(!rig.draft.try_again(read));
    rig.fails(again, Failure::Unreachable);
    // A refresh tries it too. Pressing Try again meanwhile waits for it.
    rig.later(60);
    let refresh = rig.asks(json!({}));
    assert_eq!(rig.draft.off(), Some(Off::ReadFailed(again)));
    assert!(rig.draft.try_again(again));
    rig.quiet();
    assert_eq!(rig.draft.off(), Some(Off::Reading));
    rig.answers(refresh, page_with(""));
    assert!(rig.live());
}
