//! A save whose answer is lost, whose daemon link goes, or whose dialog
//! closes: what is read, that nothing is written again, and what a late
//! answer may still change.

use alfonso_core::wire::settings::Show;

use super::*;

fn entry() -> Value {
    json!({ "access": "folders_internet", "command": "notes-index" })
}

/// The apply of a press is out.
fn applying() -> Runtime<App> {
    let mut rt = reviewed(By::Pointer);
    press(&mut rt, keys::SAVE_PROGRAM);
    let plan = exact_plan(&rt);
    answer_plan(&mut rt, plan);
    assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0));
    rt
}

/// The same after its answer was lost: the settings are read once.
fn apply_lost() -> Runtime<App> {
    let mut rt = applying();
    answer_apply(&mut rt, Answer::Lost);
    assert!(shows(&rt, save::CHECKING));
    assert_eq!(sent_so_far(&rt), looked(1));
    rt
}

/// One apply, and `shows` reads of the settings after it.
fn looked(shows: usize) -> Sent {
    Sent {
        shows,
        ..writes(0, 1, 1, 0)
    }
}

#[test]
fn a_lost_apply_that_saved_goes_on_and_reads_no_settings_twice() {
    let mut rt = apply_lost();
    let before = counts(&rt);
    answer_lost_apply(&mut rt, Some(show_entry(&entry())));
    assert_eq!(shown(&rt), Some(Stdio::Install));
    assert_eq!(sent_so_far(&rt), looked(1));
    assert_eq!(
        counts(&rt),
        [before[0] + 1, before[1], before[2], before[3]],
        "the page reads the adapter's list, and has the settings"
    );
}

#[test]
fn a_lost_apply_that_saved_nothing_says_so() {
    let mut rt = apply_lost();
    answer_lost_apply(&mut rt, Some(show_of(&["other"])));
    assert!(shows(&rt, save::NOT_SAVED));
    assert!(enabled(&rt, keys::SAVE_PROGRAM));
    assert_eq!(sent_so_far(&rt), looked(1));
}

#[test]
fn a_lost_apply_that_cant_be_told_offers_check_again() {
    let folders = json!({ "access": "folders_internet", "command": "notes-index",
        "folders": ["/home/ada/Other"] });
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = apply_lost();
        // Another entry under the name, and then a read that fails.
        let mut reads = 1;
        for show in [Some(show_entry(&folders)), None] {
            answer_lost_apply(&mut rt, show);
            assert!(shows(&rt, save::CANT_TELL), "{by:?}");
            assert!(!enabled(&rt, keys::SAVE_PROGRAM), "{by:?}");
            settle(&mut rt);
            assert_eq!(sent_so_far(&rt), looked(reads), "{by:?}: none by itself");
            by.press(&mut rt, keys::CHECK_SAVE);
            settle(&mut rt);
            reads += 1;
            assert_eq!(sent_so_far(&rt), looked(reads), "{by:?}");
            assert!(shows(&rt, save::CHECKING), "{by:?}");
        }
        answer_lost_apply(&mut rt, Some(show_entry(&entry())));
        assert_eq!(shown(&rt), Some(Stdio::Install), "{by:?}");
    }
}

/// The answers an old link still gives, after a new one is there.
fn late(rt: &mut Runtime<App>, answer: Answer) {
    answer_apply(rt, answer);
}

#[test]
fn a_new_link_while_a_key_is_kept_or_planned_saves_nothing() {
    let mut rt = reviewed_with_secrets(&["TOKEN"]);
    press(&mut rt, keys::SAVE_PROGRAM);
    relink(&mut rt, Some(2));
    assert!(shows(&rt, save::NOT_SAVED));
    assert_eq!(sent_so_far(&rt), writes(1, 0, 0, 0));
    // The old link's answer changes nothing, and leaves the name free.
    answer(&mut rt, "apikey.create", key_kept("TOKEN"));
    assert_eq!(sent_so_far(&rt), writes(1, 0, 0, 0));
    answer_all(&mut rt);
    answer(&mut rt, "connectors.list", vault_lists(&[]));
    assert_eq!(said_of(&rt, 0).as_deref(), Some(variables::STOP_MAYBE));
    assert!(enabled(&rt, keys::SAVE_PROGRAM));

    let mut rt = reviewed(By::Pointer);
    press(&mut rt, keys::SAVE_PROGRAM);
    let plan = exact_plan(&rt);
    relink(&mut rt, None);
    assert!(shows(&rt, save::NOT_SAVED));
    relink(&mut rt, Some(2));
    answer_all(&mut rt);
    assert!(shows(&rt, save::HELD), "the plan's call hasn't ended");
    answer_plan(&mut rt, plan);
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 0), "never applied");
    assert!(enabled(&rt, keys::SAVE_PROGRAM));
}

/// After a new link the plan is asked for first, then the settings, each
/// once; the apply's own late answer says nothing any more.
#[test]
fn a_new_link_while_applying_reads_the_plan_and_the_settings() {
    let read = Sent {
        plan_gets: 1,
        ..looked(1)
    };
    type Case = (
        &'static str,
        Option<bool>,
        fn() -> Show,
        Option<&'static str>,
    );
    let cases: [Case; 4] = [
        ("saved", Some(false), || show_entry(&entry()), None),
        ("gone", Some(false), || show_of(&[]), Some(save::NOT_SAVED)),
        (
            "waits",
            Some(true),
            || show_of(&[]),
            Some(save::STILL_ASKING),
        ),
        ("unread", None, || show_of(&[]), Some(save::CANT_TELL)),
    ];
    for (case, stands, show, said) in cases {
        let mut rt = applying();
        relink(&mut rt, None);
        assert!(shows(&rt, save::CHECKING), "{case}");
        assert_eq!(sent_so_far(&rt), looked(0), "{case}: no link to read on");
        relink(&mut rt, Some(2));
        assert_eq!(asked(&rt, "config.plan_get"), 1, "{case}");
        late(&mut rt, Answer::Applied(8));
        assert_eq!(shown(&rt), Some(Stdio::Review), "{case}: an old answer");
        rt.update(|s, _| reads::answer_plan_get_for_test(s, stands));
        settle(&mut rt);
        assert_eq!(sent_so_far(&rt), read, "{case}");
        answer_lost_apply(&mut rt, Some(show()));
        match said {
            Some(said) => assert!(shows(&rt, said), "{case}"),
            None => assert_eq!(shown(&rt), Some(Stdio::Install), "{case}"),
        }
        assert_eq!(sent_so_far(&rt), read, "{case}");
    }
}

/// A read lost with its link isn't sent again by itself.
#[test]
fn a_new_link_while_checking_waits_for_check_again() {
    let mut rt = apply_lost();
    relink(&mut rt, Some(2));
    assert!(shows(&rt, save::CANT_TELL));
    assert_eq!(sent_so_far(&rt), looked(1));
    press(&mut rt, keys::CHECK_SAVE);
    settle(&mut rt);
    assert_eq!(asked(&rt, "config.plan_get"), 1);
}

/// Opens the dialog again and fills in the same program, up to its review.
fn again(rt: &mut Runtime<App>) {
    open(rt);
    settle(rt);
    answer_all(rt);
    type_into(rt, keys::PROGRAM_NAME, "Notes index");
    type_into(rt, keys::PROGRAM, "notes-index");
    to_review(rt, By::Pointer);
}

/// Closing sends none of the later steps. The name stays held, for any
/// opening, until the request that was out ends; then its answer changes
/// nothing in the new opening.
#[test]
fn closing_ends_the_press_and_the_name_is_held_until_the_request_ends() {
    // While a key is kept.
    let mut rt = reviewed_with_secrets(&["TOKEN"]);
    press(&mut rt, keys::SAVE_PROGRAM);
    rt.update(crate::dialog::close);
    settle(&mut rt);
    again(&mut rt);
    assert!(shows(&rt, save::HELD) && !enabled(&rt, keys::SAVE_PROGRAM));
    answer(&mut rt, "apikey.create", key_kept("TOKEN"));
    assert_eq!(sent_so_far(&rt), writes(1, 0, 0, 0));
    assert!(enabled(&rt, keys::SAVE_PROGRAM) && !shows(&rt, save::HELD));

    // While it is planned: the plan is neither applied nor discarded.
    let mut rt = reviewed(By::Pointer);
    press(&mut rt, keys::SAVE_PROGRAM);
    let plan = exact_plan(&rt);
    rt.update(crate::dialog::close);
    settle(&mut rt);
    again(&mut rt);
    assert!(shows(&rt, save::HELD) && !enabled(&rt, keys::SAVE_PROGRAM));
    answer_plan(&mut rt, plan);
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 0));
    assert!(enabled(&rt, keys::SAVE_PROGRAM));

    // While it is applied.
    let mut rt = applying();
    rt.update(crate::dialog::close);
    settle(&mut rt);
    again(&mut rt);
    assert!(shows(&rt, save::HELD));
    let before = counts(&rt);
    answer_apply(&mut rt, Answer::Applied(8));
    assert_eq!(shown(&rt), Some(Stdio::Review), "not this opening's save");
    assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0));
    assert_eq!(counts(&rt), before, "and nothing is read for it");
    assert!(!rt.state.data.settings_safety.program_saving());
}

/// Taken to another window while its apply is out, the dialog arrives as a
/// new opening on the form, which can't save the name until that ends.
#[test]
fn a_second_window_cant_save_the_name_while_the_first_ones_apply_is_out() {
    let mut rt = applying();
    rt.update(|s, _| {
        s.open_test_window("b");
        let now = crate::gate::now(s);
        *s.windows.get_mut(Some("b")).gate = Gate::settled(now);
    });
    crate::dialog::one_holder::answer_raises(Activation::Denied);
    rt.set_window_key(Some("b"));
    rt.update(super::super::super::open);
    rt.set_window_key(None);
    settle(&mut rt);
    answer_all(&mut rt);
    let blocked = |rt: &Runtime<App>| {
        let opened = super::super::super::opened(&rt.state, Some("b")).expect("it moved");
        assert_eq!(opened.stdio.page(), Some(Stdio::Form));
        assert!(opened.stdio.saving().attempt().is_none());
        opened
            .stdio
            .saving()
            .approval(
                opened.core.opening(),
                reads::saves(&rt.state),
                &opened.stdio.form,
                &opened.stdio.variables,
                Some(1),
            )
            .err()
    };
    assert_eq!(blocked(&rt), Some(save::Blocked::Held));
    answer_apply(&mut rt, Answer::Applied(8));
    assert_eq!(blocked(&rt), None);
    assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0));
}
