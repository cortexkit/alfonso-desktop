//! What becomes of a change whose answer is lost, and of one whose dialog
//! closed: reads alone tell, and nothing is sent again.

use super::*;

#[test]
fn a_lost_plan_changed_nothing_and_isnt_asked_for_again() {
    let mut rt = pressed();
    let before = read(&rt);
    answer_sandbox_plan(&mut rt, Planned::Lost);
    assert!(shows(&rt, rules::NOT_CHANGED));
    assert!(on(&rt, keys::APPLY_SANDBOX));
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 0));
    assert_eq!(read(&rt), before);
}

/// After a lost apply its plan is looked for first, then the settings. Only
/// the whole entry says that it was changed.
#[test]
fn a_lost_apply_is_told_by_reads_alone() {
    let offline = entry("folders_offline", &[FOLDER, JOURNAL]);
    let changed = settings(GENERATION + 1, &offline, &json!({}));
    let same = settings(GENERATION, &online(), &json!({}));
    let mut half = offline.clone();
    half["folders"] = json!([FOLDER]);
    let unlike = settings(GENERATION + 1, &half, &json!({}));
    for (show, said) in [
        (Some(changed.clone()), None),
        (Some(same), Some(rules::NOT_CHANGED)),
        (Some(unlike), Some(rules::CANT_TELL)),
        (None, Some(rules::CANT_TELL)),
    ] {
        let mut rt = applying(&json!({}));
        answer_sandbox_apply(&mut rt, Answer::Lost);
        assert!(shows(&rt, rules::CHECKING));
        let sent = |plan_gets, shows| Sent {
            plan_gets,
            shows,
            ..writes(0, 1, 1, 0)
        };
        assert_eq!(sent_so_far(&rt), sent(1, 0));
        find(&mut rt, Found::Gone);
        assert_eq!(sent_so_far(&rt), sent(1, 1));
        answer_settling(&mut rt, show);
        let Some(words) = said else {
            assert!(opened(&rt).is_none(), "it was changed: the dialog closes");
            continue;
        };
        assert!(shows(&rt, words), "{words}");
        assert_eq!(sent_so_far(&rt), sent(1, 1));
        if words == rules::CANT_TELL {
            assert!(!on(&rt, keys::APPLY_SANDBOX));
            enter(&mut rt, keys::CHECK_SANDBOX);
            settle(&mut rt);
            assert_eq!(sent_so_far(&rt), sent(1, 2), "one more read");
            answer_settling(&mut rt, Some(changed.clone()));
            assert!(opened(&rt).is_none());
        }
        assert_eq!(sent_so_far(&rt).applies, 1);
    }
}

#[test]
fn a_change_that_still_waits_after_the_link_changed_says_so() {
    let mut rt = applying(&json!({}));
    relink(&mut rt, Some(2));
    assert_eq!(sent_so_far(&rt).plan_gets, 1);
    find(&mut rt, Found::Waits);
    assert!(shows(&rt, rules::PENDING));
    // The old link's answer comes to nothing here.
    answer_sandbox_apply(&mut rt, Answer::Applied(GENERATION + 1));
    assert!(shows(&rt, rules::PENDING));
    press(&mut rt, keys::CHECK_SANDBOX);
    settle(&mut rt);
    assert_eq!(sent_so_far(&rt).plan_gets, 2);
    find(&mut rt, Found::Failed);
    assert!(shows(&rt, rules::CANT_TELL));
    assert_eq!((sent_so_far(&rt).plans, sent_so_far(&rt).applies), (1, 1));
}

/// A plan on its way when the link changed was never applied.
#[test]
fn a_link_change_while_the_plan_is_out_changed_nothing() {
    let mut rt = pressed();
    relink(&mut rt, Some(2));
    assert!(shows(&rt, rules::NOT_CHANGED));
    let plan = plan_of(&rt, &online(), &json!({}));
    answer_sandbox_plan(&mut rt, Planned::Plans(vec![plan]));
    assert_eq!(sent_so_far(&rt).applies, 0);
    assert_eq!(sent_so_far(&rt).plan_gets, 0);
}

#[test]
fn closing_stops_what_isnt_sent_and_a_late_answer_reaches_no_new_opening() {
    // While the plan is out: it is dropped when it comes.
    let mut rt = pressed();
    press(&mut rt, keys::CANCEL);
    settle(&mut rt);
    assert!(opened(&rt).is_none());
    reopen(&mut rt);
    press(&mut rt, &keys::sandbox(Access::Full));
    press(&mut rt, keys::SANDBOX_DONE);
    settle(&mut rt);
    assert!(
        !on(&rt, keys::APPLY_SANDBOX),
        "the first press holds the server"
    );
    assert!(shows(&rt, APPLYING));
    let plan = plan_of(&rt, &online(), &json!({}));
    answer_sandbox_plan(&mut rt, Planned::Plans(vec![plan]));
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 1));
    assert!(on(&rt, keys::APPLY_SANDBOX), "the server is free again");
    assert!(
        shows(&rt, "No sandbox \u{b7} runs as you"),
        "the new review stays"
    );
    drop(rt);

    // While the apply is out: its answer changes nothing in a new opening.
    let mut rt = applying(&json!({}));
    press(&mut rt, keys::CANCEL);
    settle(&mut rt);
    reopen(&mut rt);
    answer_sandbox_apply(&mut rt, Answer::Lost);
    assert!(opened(&rt).is_some());
    assert_eq!(source::sides(&rt.state).progress(), Progress::Idle);
    assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0), "nothing follows it");
}

/// Escape closes the dialog from each of its pages, and nothing was sent.
#[test]
fn escape_closes_the_dialog_and_the_keyboard_is_back_on_its_button() {
    let mut rt = side();
    let button = change_key(pane(&rt));
    enter(&mut rt, &button);
    wait(&mut rt, "the dialog opens", |rt| opened(rt).is_some());
    answer_show(&mut rt, Some(settings(GENERATION, &online(), &json!({}))));
    key(&mut rt, Key::Escape);
    settle(&mut rt);
    assert!(opened(&rt).is_none());
    assert_eq!(focused(&rt), Some(change_key(pane(&rt))));
    nothing_written(&rt);
}
