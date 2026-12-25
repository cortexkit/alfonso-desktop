//! A press held down: what ends it before the release, and what doesn't.

use super::*;

#[test]
fn a_held_press_goes_at_its_release() {
    let mut rig = Rig::new();
    let held = rig.draft.hold(&never()).unwrap();
    rig.quiet();
    assert!(!rig.draft.holds_change());
    assert!(rig.draft.release(held, &never()));
    rig.asks(change_on("", &never()));
    // Only once.
    assert!(!rig.draft.release(held, &never()));
}

#[test]
fn a_held_press_that_leaves_its_control_sends_nothing() {
    let mut rig = Rig::new();
    let held = rig.draft.hold(&never()).unwrap();
    assert!(rig.draft.let_go(held));
    assert!(!rig.draft.release(held, &never()));
    rig.quiet();
}

#[test]
fn replies_to_the_queue_leave_a_held_press_alone() {
    let mut rig = Rig::new();
    rig.press(&speed());
    rig.press(&below_bar());
    let sent = rig.asks(change_on("", &speed()));
    let held = rig.draft.hold(&never()).unwrap();
    rig.answers(sent, page_with("a"));
    let sent = rig.asks(change_on("a", &below_bar()));
    rig.fails(sent, Failure::InvalidChange(None));
    assert!(rig.draft.release(held, &never()));
    rig.asks(change_on("a", &never()));
}

#[test]
fn a_held_press_whose_target_went_or_was_locked_sends_nothing() {
    let locked = at_cell(TERRA, MASON, "/locked");
    let id = at_cell(TERRA, MASON, "");
    let id = id.split("/tasks").next().unwrap().to_owned() + "/id";
    for (pointer, value) in [
        (locked, json!("set_for_all_computers")),
        (id, json!("openai/another")),
    ] {
        let mut rig = Rig::new();
        rig.press(&speed());
        rig.press(&below_bar());
        let sent = rig.asks(change_on("", &speed()));
        let held = rig.draft.hold(&never()).unwrap();
        rig.answers(sent, with(page_with("a"), &[(&pointer, value)]));
        let sent = rig.asks(change_on("a", &below_bar()));
        // It stays ended, even if the next reply has it back.
        rig.answers(sent, page_with("ab"));
        assert!(!rig.draft.release(held, &never()), "{pointer}");
        rig.quiet();
    }
}

#[test]
fn a_held_press_on_a_control_that_now_means_something_else_sends_nothing() {
    // The switch was off at the press and is on at the release.
    let paid = |on| {
        own(Change::PaidAutomatic {
            plan: "openai-platform".into(),
            on,
        })
    };
    let mut rig = Rig::new();
    let held = rig.draft.hold(&paid(true)).unwrap();
    assert!(!rig.draft.release(held, &paid(false)));
    rig.quiet();
    // The same press on an order that was changed meanwhile.
    let mut rig = Rig::new();
    let order = own(Change::TaskOrder {
        task: SUMMARY.into(),
        order: vec!["openai/gpt-6.2-sol:high".into()],
    });
    rig.press(&speed());
    let sent = rig.asks(change_on("", &speed()));
    let held = rig.draft.hold(&order).unwrap();
    let entries = at_task(SUMMARY, "/order/entries");
    rig.answers(sent, with(page_with("a"), &[(&entries, json!([]))]));
    assert!(!rig.draft.release(held, &order));
    rig.quiet();
}

/// Presses `change` in another window, which this rig's first poll sends.
fn asked(rig: &mut Rig, letters: &str, change: &AskedChange) -> RequestId {
    rig.press(change);
    rig.asks(change_on(letters, change))
}

#[test]
fn everything_that_ends_a_held_press() {
    type Between = (&'static str, fn(&mut Rig));
    let between: [Between; 7] = [
        ("discard", |rig| assert!(rig.draft.discard())),
        ("save", |rig| {
            assert!(rig.draft.begin_save().is_some());
            assert!(rig.draft.end_save(SaveEnd::Kept));
        }),
        ("stale", |rig| {
            let sent = asked(rig, "a", &speed());
            rig.fails(sent, moved());
        }),
        ("failure", |rig| {
            let sent = asked(rig, "a", &speed());
            rig.fails(sent, Failure::Unreachable);
            assert!(rig.draft.try_again(sent));
            let sent = rig.asks(change_on("a", &speed()));
            rig.answers(sent, page_with("ab"));
        }),
        ("link", |rig| {
            rig.draft.link_changed(true);
            let sent = rig.asks(draft_of("a"));
            rig.answers(sent, page_with("a"));
        }),
        ("eligibility", |rig| {
            rig.draft.set_eligible(false);
            rig.draft.set_eligible(true);
            let sent = rig.asks(draft_of("a"));
            rig.answers(sent, page_with("a"));
        }),
        ("simulation", |rig| {
            let base = rig.draft.page().unwrap().base.clone();
            assert!(rig.draft.simulation_refused(&base));
        }),
    ];
    for (name, happens) in between {
        let mut rig = Rig::changed();
        let held = rig.draft.hold(&never()).unwrap();
        happens(&mut rig);
        assert!(!rig.draft.release(held, &never()), "{name}");
        rig.quiet();
    }
    // The settings changed under a page without a draft.
    let mut rig = Rig::new();
    let sent = asked(&mut rig, "", &speed());
    let held = rig.draft.hold(&never()).unwrap();
    rig.fails(sent, moved());
    let read = rig.asks(json!({}));
    rig.answers(read, page_with(""));
    assert!(!rig.draft.release(held, &never()));
    rig.quiet();
}

#[test]
fn a_refresh_waits_for_a_held_press_and_ends_one_that_began_after_it() {
    let mut rig = Rig::new();
    let held = rig.draft.hold(&never()).unwrap();
    rig.draft.read_again();
    rig.later(120);
    rig.quiet();
    assert!(rig.draft.let_go(held));
    let refresh = rig.asks(json!({}));
    let held = rig.draft.hold(&never()).unwrap();
    rig.answers(refresh, page_with(""));
    assert!(!rig.draft.release(held, &never()));
    rig.quiet();
}
