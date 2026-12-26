//! What happens around the page: the connection, whether routing serves the
//! page, a save under way, and a simulation's refusal.

use super::*;

#[test]
fn nothing_is_read_before_a_window_shows_a_page_routing_serves() {
    let now = Instant::now();
    let mut draft = PageDraft::default();
    assert!(!draft.stands());
    draft.shown_in(1);
    assert_eq!(draft.poll(now).request, None);
    let mut draft = PageDraft::default();
    draft.set_eligible(true);
    assert!(draft.stands());
    assert_eq!(draft.poll(now).request, None);
    draft.shown_in(1);
    assert!(draft.poll(now).request.is_some());
}

#[test]
fn a_new_connection_drops_the_queue_and_asks_the_draft_again() {
    let mut rig = Rig::changed();
    rig.press(&never());
    rig.press(&speed());
    let sent = rig.asks(change_on("a", &never()));
    let link = rig.draft.link();
    rig.draft.link_changed(true);
    assert_ne!(rig.draft.link(), link);
    assert_eq!(rig.draft.unused(), Some(Unused::LinkChanged));
    assert_eq!(rig.draft.pending(&Control::of(&speed())), None);
    assert!(rig.draft.holds_change() && !rig.live());
    let again = rig.asks(draft_of("a"));
    // The reply over the old connection comes late.
    let late = Ok(decoded(&page_with("ab")));
    assert!(!rig.draft.answered(sent, late));
    assert_eq!(rig.shown(), edits("a"));
    rig.answers(again, page_with("a"));
    assert!(rig.live() && rig.draft.settled());
    rig.quiet();
}

#[test]
fn a_new_connection_says_so_only_when_it_dropped_a_press() {
    let mut rig = Rig::changed();
    rig.draft.read_again();
    rig.asks(draft_of("a"));
    rig.draft.link_changed(true);
    assert_eq!(rig.draft.unused(), None);
    // The press whose reply was lost counts, though it isn't out any more.
    let mut rig = Rig::changed();
    rig.press(&never());
    let sent = rig.asks(change_on("a", &never()));
    rig.fails(sent, Failure::Unreachable);
    rig.draft.link_changed(true);
    assert_eq!(rig.draft.unused(), Some(Unused::LinkChanged));
    assert!(!rig.draft.try_again(sent));
    rig.asks(draft_of("a"));
    // So does a drag, whose release can't be used now.
    let mut rig = Rig::new();
    let drag = rig.draft.start_drag(Slider::QualityScale).unwrap();
    rig.draft.drag_to(drag, 2000.into());
    let sent = rig.asks(change_on("", &scale(Some(2000))));
    rig.answers(sent, page_with("a"));
    rig.draft.link_changed(true);
    assert_eq!(rig.draft.unused(), Some(Unused::LinkChanged));
    assert!(!rig.draft.end_drag(drag, 1900.into()));
    rig.asks(draft_of("a"));
}

#[test]
fn a_new_connection_without_a_draft_reads_the_page_again() {
    let mut rig = Rig::new();
    rig.press(&never());
    rig.asks(change_on("", &never()));
    rig.draft.link_changed(true);
    // The first press was all there was, so no change is held.
    assert!(!rig.draft.holds_change());
    assert_eq!(rig.draft.unused(), Some(Unused::LinkChanged));
    let read = rig.asks(json!({}));
    rig.answers(read, page_with(""));
    assert!(rig.live());
}

#[test]
fn a_connection_that_ends_keeps_the_draft_until_the_next_one() {
    let mut rig = Rig::changed();
    rig.draft.link_changed(false);
    assert!(rig.draft.stands());
    assert_eq!(rig.draft.off(), Some(Off::NotEligible));
    rig.later(600);
    rig.quiet();
    rig.draft.link_changed(true);
    assert_eq!(rig.draft.off(), Some(Off::AskingAgain));
    rig.asks(draft_of("a"));
    // Without a draft the page ends, and starts from the beginning.
    let mut rig = Rig::new();
    rig.press(&never());
    rig.asks(change_on("", &never()));
    rig.draft.link_changed(false);
    assert!(!rig.draft.stands() && rig.draft.page().is_none());
    rig.quiet();
    rig.draft.link_changed(true);
    assert_eq!(rig.draft.off(), Some(Off::Reading));
    assert_eq!(rig.draft.unused(), Some(Unused::LinkChanged));
    rig.asks(json!({}));
}

/// A connection that is gone for a moment leaves the page in sight, with its
/// controls as they were. They ask for nothing before the next connection
/// serves the page.
#[test]
fn a_page_stands_until_the_next_connection_says_who_serves_it() {
    for unsettle in [PageDraft::link_unsettled as fn(&mut PageDraft), |draft| {
        draft.out_of_reach();
    }] {
        let mut rig = Rig::new();
        unsettle(&mut rig.draft);
        assert!(rig.draft.stands() && rig.draft.page().is_some());
        assert_eq!(rig.draft.drawn_off(), None);
        assert_eq!(rig.draft.takes(&never()), Ok(()));
        assert_eq!(
            rig.draft.press(&never(), By::Press),
            Err(Shut::Off(Off::NotEligible))
        );
        rig.later(600);
        rig.quiet();
        rig.draft.link_unsettled();
        assert!(rig.draft.set_eligible(true));
        assert!(rig.live());

        unsettle(&mut rig.draft);
        assert!(rig.draft.set_eligible(false));
        assert!(!rig.draft.stands() && rig.draft.page().is_none());
    }
    // Nothing was read yet, so nothing stands.
    let mut draft = PageDraft::default();
    draft.set_eligible(true);
    draft.link_unsettled();
    assert!(!draft.stands());
}

#[test]
fn a_stale_draft_stays_stale_on_a_new_connection() {
    let mut rig = Rig::changed();
    rig.draft.read_again();
    let sent = rig.asks(draft_of("a"));
    rig.fails(sent, moved());
    rig.draft.link_changed(false);
    assert_eq!(rig.draft.off(), Some(Off::NotEligible));
    rig.draft.link_changed(true);
    assert_eq!(rig.draft.off(), Some(Off::Stale));
    rig.later(600);
    rig.quiet();
    assert!(rig.draft.discard());
    rig.asks(json!({}));
}

#[test]
fn a_draft_routing_stopped_serving_is_kept_and_asked_again() {
    let mut rig = Rig::changed();
    assert!(rig.draft.set_eligible(false));
    assert!(rig.draft.stands() && rig.draft.can_discard());
    assert_eq!(rig.draft.off(), Some(Off::NotEligible));
    assert_eq!(rig.draft.takes(&never()), Err(Shut::Off(Off::NotEligible)));
    assert_eq!(rig.draft.begin_save(), None);
    rig.draft.read_again();
    rig.later(600);
    rig.quiet();
    assert!(rig.draft.set_eligible(true));
    assert_eq!(rig.draft.off(), Some(Off::AskingAgain));
    let again = rig.asks(draft_of("a"));
    rig.answers(again, page_with("a"));
    assert!(rig.live());
    rig.quiet();
}

#[test]
fn a_draft_routing_stopped_serving_can_be_discarded() {
    let mut rig = Rig::changed();
    rig.draft.set_eligible(false);
    assert!(rig.draft.discard());
    // Nothing is asked, and the module's list of settings takes over.
    assert!(!rig.draft.stands() && !rig.draft.holds_change());
    rig.later(600);
    rig.quiet();
    rig.draft.set_eligible(true);
    assert_eq!(rig.draft.off(), Some(Off::Reading));
    rig.asks(json!({}));
}

#[test]
fn presses_routing_stopped_serving_wait_for_the_draft_asked_again() {
    // One out and one behind it: both are kept, in their order.
    let mut rig = Rig::changed();
    rig.press(&never());
    rig.press(&speed());
    let sent = rig.asks(change_on("a", &never()));
    rig.draft.set_eligible(false);
    for press in [never(), speed()] {
        assert_eq!(rig.draft.pending(&Control::of(&press)), Some(&press));
    }
    rig.quiet();
    assert!(!rig.draft.answered(sent, Err(Failure::Unreachable)));
    rig.draft.set_eligible(true);
    let again = rig.asks(draft_of("a"));
    rig.answers(again, page_with("a"));
    let sent = rig.asks(change_on("a", &never()));
    rig.answers(sent, page_with("ab"));
    let sent = rig.asks(change_on("ab", &speed()));
    // The same for one that failed. Its Try again went with the failure.
    rig.fails(sent, Failure::Unreachable);
    rig.draft.set_eligible(false);
    assert!(!rig.draft.try_again(sent));
    rig.draft.set_eligible(true);
    let again = rig.asks(draft_of("ab"));
    rig.answers(again, page_with("ab"));
    rig.asks(change_on("ab", &speed()));

    // The very first press is a change held too. There are no edits to ask
    // with yet, so the page is read as saved, and the press checked on it.
    let mut rig = Rig::new();
    rig.press(&never());
    rig.asks(change_on("", &never()));
    rig.draft.set_eligible(false);
    assert!(rig.draft.stands());
    rig.draft.set_eligible(true);
    let again = rig.asks(json!({}));
    assert_eq!(rig.draft.off(), Some(Off::AskingAgain));
    rig.answers(again, with(page_with(""), &[("/base", newer_base())]));
    rig.quiet();
    assert_eq!(rig.draft.unused(), Some(Unused::SettingsChanged));
    assert!(!rig.draft.holds_change());
}

#[test]
fn a_page_without_a_change_ends_when_routing_stops_serving_it() {
    let mut rig = Rig::new();
    rig.draft.read_again();
    let refresh = rig.asks(json!({}));
    assert!(rig.draft.set_eligible(false));
    assert!(!rig.draft.stands() && rig.draft.page().is_none());
    assert!(!rig.draft.answered(refresh, Ok(decoded(&page_with("")))));
    assert!(!rig.draft.set_eligible(false));
    rig.quiet();
}

#[test]
fn a_drag_routing_stopped_serving_can_still_be_given_up() {
    let mut rig = Rig::new();
    let drag = rig.draft.start_drag(Slider::QualityScale).unwrap();
    rig.draft.drag_to(drag, 2000.into());
    let sent = rig.asks(change_on("", &scale(Some(2000))));
    rig.answers(sent, page_with("a"));
    rig.draft.set_eligible(false);
    assert!(!rig.draft.drag_to(drag, 1900.into()));
    assert!(rig.draft.undo_drag(drag));
    rig.quiet();
    rig.draft.set_eligible(true);
    let again = rig.asks(draft_of("a"));
    rig.answers(again, page_with("a"));
    let undo = rig.asks(draft_of(""));
    rig.answers(undo, page_with(""));
    assert!(!rig.draft.holds_change());
}

#[test]
fn a_save_starts_only_from_a_draft_with_nothing_on_its_way() {
    let mut rig = Rig::new();
    assert!(!rig.draft.settled(), "no change");
    rig.press(&never());
    assert!(!rig.draft.settled(), "queued");
    let sent = rig.asks(change_on("", &never()));
    assert!(!rig.draft.settled(), "out");
    rig.answers(sent, page_with("a"));
    rig.draft.read_again();
    let refresh = rig.asks(draft_of("a"));
    assert!(!rig.draft.settled(), "a refresh out");
    rig.answers(refresh, page_with("a"));
    let drag = rig.draft.start_drag(Slider::QualityScale).unwrap();
    assert!(!rig.draft.settled(), "a drag");
    rig.draft.undo_drag(drag);
    let start = rig.draft.begin_save().unwrap();
    assert_eq!(serde_json::to_value(&start.draft).unwrap(), draft_of("a"));
    assert_eq!(start.link, rig.draft.link());
    assert_eq!(Some(&start.page), rig.draft.page());
    // Only one, and nothing else meanwhile.
    assert_eq!(rig.draft.begin_save(), None);
    assert_eq!(rig.draft.off(), Some(Off::Saving));
    assert!(rig.draft.holds_change() && !rig.draft.discard());
}

/// A save under way over a draft with one edit.
fn saving() -> Rig {
    let mut rig = Rig::changed();
    assert!(rig.draft.begin_save().is_some());
    rig
}

#[test]
fn after_a_save_the_page_is_read_before_a_control_works() {
    let mut rig = saving();
    assert!(rig.draft.end_save(SaveEnd::Applied));
    assert!(!rig.draft.end_save(SaveEnd::Applied));
    // The last reply stays on screen, and is no draft any more.
    assert_eq!(rig.shown(), edits("a"));
    assert!(!rig.draft.holds_change());
    assert_eq!(rig.draft.draft(), None);
    assert_eq!(rig.draft.off(), Some(Off::Reading));
    let read = rig.asks(json!({}));
    rig.fails(read, Failure::Unreachable);
    assert_eq!(rig.draft.off(), Some(Off::ReadFailed(read)));
    assert!(rig.draft.try_again(read));
    let read = rig.asks(json!({}));
    let newer = with(page_with(""), &[("/base", newer_base())]);
    rig.answers(read, newer);
    assert!(rig.live());
}

#[test]
fn a_save_that_ends_otherwise_keeps_the_draft() {
    let mut rig = saving();
    rig.draft.end_save(SaveEnd::Kept);
    assert!(rig.live() && rig.draft.settled());
    rig.quiet();

    let mut rig = saving();
    rig.draft.end_save(SaveEnd::AskAgain);
    assert_eq!(rig.draft.off(), Some(Off::AskingAgain));
    rig.asks(draft_of("a"));

    let mut rig = saving();
    let shown = with(page_with("a"), &[("/catalog/version", json!("1041"))]);
    let shown = decoded(&shown);
    rig.draft.end_save(SaveEnd::Shown(Box::new(shown.clone())));
    assert_eq!(rig.draft.page().map(|page| &**page), Some(&shown));
    assert!(rig.draft.settled());

    let mut rig = saving();
    rig.draft.end_save(SaveEnd::Stale);
    assert_eq!(rig.draft.off(), Some(Off::Stale));
    rig.quiet();
}

#[test]
fn what_changed_during_a_save_counts_when_it_ends() {
    // The connection changed, or routing stopped serving the page and
    // serves it again: a draft that is kept is asked for again.
    let changes: [fn(&mut Rig); 2] = [
        |rig| rig.draft.link_changed(true),
        |rig| {
            rig.draft.set_eligible(false);
            rig.draft.set_eligible(true);
        },
    ];
    for change in changes {
        let mut rig = saving();
        change(&mut rig);
        rig.quiet();
        assert_eq!(rig.draft.off(), Some(Off::Saving));
        rig.draft.end_save(SaveEnd::Kept);
        assert_eq!(rig.draft.off(), Some(Off::AskingAgain));
        rig.asks(draft_of("a"));
    }
    // Routing doesn't serve the page when it ends.
    let mut rig = saving();
    rig.draft.set_eligible(false);
    assert!(rig.draft.stands());
    rig.draft.end_save(SaveEnd::Kept);
    assert_eq!(rig.draft.off(), Some(Off::NotEligible));
    assert!(rig.draft.can_discard());
    let mut rig = saving();
    rig.draft.set_eligible(false);
    rig.draft.end_save(SaveEnd::Applied);
    assert!(!rig.draft.stands());
    rig.quiet();
}

#[test]
fn a_simulation_refused_for_changed_settings_means_the_same_for_the_draft() {
    let base = |rig: &Rig| rig.draft.page().unwrap().base.clone();
    let mut rig = Rig::changed();
    let asked = base(&rig);
    assert!(rig.draft.simulation_refused(&asked));
    assert_eq!(rig.draft.off(), Some(Off::Stale));
    assert!(!rig.draft.simulation_refused(&asked));
    rig.quiet();
    // Without a draft the page is read once.
    let mut rig = Rig::new();
    let asked = base(&rig);
    assert!(rig.draft.simulation_refused(&asked));
    assert_eq!(rig.draft.unused(), None);
    let read = rig.asks(json!({}));
    rig.answers(read, with(page_with(""), &[("/base", newer_base())]));
    // One asked on settings the page no longer shows says nothing new.
    assert!(!rig.draft.simulation_refused(&asked));
    rig.quiet();
}
