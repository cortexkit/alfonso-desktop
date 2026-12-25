//! An apply whose answer was lost, or whose connection ended after it was
//! sent. The module's settings tell what happened, and the plan is never
//! given back.

use super::*;

/// The apply's answer is lost on a connection that stands.
fn lost() -> Rig {
    let mut rig = Rig::applying();
    rig.apply(ApplyAnswer::Lost);
    rig.sends(&[show_call()]);
    assert_eq!(rig.says(), Some(Says::Saving));
    assert!(!rig.save.can_discard(&rig.draft));
    rig
}

/// The connection ended with the apply out.
fn cut_off() -> Rig {
    let mut rig = Rig::applying();
    rig.link(false, false);
    rig.sends(&[]);
    waits_for_a_link(&rig);
    rig
}

/// Nothing works but Discard, and the page still stands to offer it.
#[track_caller]
fn waits_for_a_link(rig: &Rig) {
    assert_eq!(rig.says(), Some(Says::Uncertain));
    assert!(rig.draft.stands() && rig.draft.off().is_some());
    assert!(rig.save.can_discard(&rig.draft));
    assert_eq!(rig.operation(), Err(NotYet::Unsettled));
}

/// Each finding of the read, and what it leaves.
#[track_caller]
fn findings(rig: fn() -> Rig) {
    let mut all = rig();
    all.show(Some(show_of(own_after(2))));
    assert_eq!(all.says(), Some(Says::Saved(TakesEffect::AtOnce)));
    assert!(!all.draft.holds_change());
    assert_eq!(all.draft.off(), Some(Off::Reading));
    all.sends(&[read()]);

    let mut none = rig();
    none.show(Some(show_of(own_after(0))));
    assert_eq!(none.says(), Some(Says::NotSaved(NotSaved::NoAnswer)));
    assert_eq!(none.draft.off(), Some(Off::AskingAgain));
    none.keeps_the_draft();
    none.sends(&[again()]);
    none.page(&sample(PAGE_CHANGE));
    assert!(none.operation().is_ok());

    let mut other = show_of(own_after(2));
    other.module_id = "daemon".into();
    let mut no_document = show_of(own_after(2));
    no_document.layers.clear();
    for show in [
        Some(show_of(own_after(1))),
        Some(other),
        Some(no_document),
        None,
    ] {
        let mut unknown = rig();
        unknown.show(show);
        assert_eq!(unknown.says(), Some(Says::Uncertain));
        assert_eq!(unknown.draft.off(), Some(Off::Stale));
        unknown.keeps_the_draft();
        unknown.draft.read_again();
        unknown.sends(&[]);
        assert!(!unknown.save.pressed(), "it stays until Discard");
        assert_eq!(unknown.says(), Some(Says::Uncertain));
        assert!(unknown.save.can_discard(&unknown.draft));
        assert!(unknown.save.discard(&mut unknown.draft));
        assert_eq!(unknown.says(), None);
        unknown.sends(&[read()]);
    }
}

#[test]
fn a_lost_answer_is_settled_by_one_read_of_the_modules_settings() {
    findings(lost);
}

#[test]
fn a_connection_that_ended_after_the_apply_is_settled_on_the_next_one() {
    findings(|| {
        let mut rig = cut_off();
        // A paired computer's connection is not this computer's.
        rig.link(false, false);
        rig.sends(&[]);
        waits_for_a_link(&rig);
        rig.link(true, true);
        rig.sends(&[show_call()]);
        rig
    });
}

#[test]
fn an_answer_over_the_old_connection_does_not_settle_it() {
    let mut rig = Rig::applying();
    let apply = rig.step.unwrap();
    // The new connection is there at once, and the app hears of the answer
    // first.
    rig.link(true, true);
    assert!(
        !rig.save
            .applied(apply, ApplyAnswer::Applied, &mut rig.draft)
    );
    rig.sends(&[show_call()]);
    // The read's connection ends as well: its answer doesn't count, and it
    // is asked for once more.
    let show = rig.step.unwrap();
    rig.link(false, false);
    let found = show_of(own_after(2));
    assert!(!rig.save.shown(show, Some(&found), &mut rig.draft));
    rig.sends(&[]);
    waits_for_a_link(&rig);
    rig.link(true, true);
    rig.sends(&[show_call()]);
    assert!(!rig.save.shown(show, Some(&found), &mut rig.draft));
    rig.show(Some(found));
    assert_eq!(rig.says(), Some(Says::Saved(TakesEffect::AtOnce)));
}

#[test]
fn the_read_needs_no_page_that_routing_serves() {
    let mut rig = Rig::applying();
    rig.draft.set_eligible(false);
    rig.sends(&[]);
    rig.apply(ApplyAnswer::Lost);
    rig.sends(&[show_call()]);
    rig.show(Some(show_of(own_after(0))));
    // The draft is kept while the page isn't served, and that is said.
    assert_eq!(rig.says(), None);
    assert_eq!(rig.draft.off(), Some(Off::NotEligible));
    rig.sends(&[]);

    let mut rig = cut_off();
    rig.link(true, false);
    rig.sends(&[show_call()]);
    rig.show(Some(show_of(own_after(2))));
    assert_eq!(rig.says(), Some(Says::Saved(TakesEffect::AtOnce)));
    assert!(!rig.draft.stands());
    rig.sends(&[]);
}

#[test]
fn discard_gives_the_read_up() {
    let mut rig = cut_off();
    assert!(rig.save.discard(&mut rig.draft));
    assert!(!rig.save.runs() && !rig.save.can_discard(&rig.draft));
    assert_eq!(rig.says(), None);
    assert!(!rig.draft.holds_change() && !rig.draft.stands());
    rig.sends(&[]);
    // The page is read from the start on the next connection, and the
    // settings aren't asked for.
    rig.link(true, true);
    rig.sends(&[read()]);
}
