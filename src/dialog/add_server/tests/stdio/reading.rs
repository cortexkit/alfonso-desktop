//! What the pages read, when, and which answers count.

use super::*;

/// Everything can be typed before anything answered; only Continue waits, and
/// each part says what it waits for.
#[test]
fn stdio_is_picked_and_filled_in_before_any_read_answered() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = program_window();
        open(&mut rt);
        settle(&mut rt);
        assert_eq!(counts(&rt), [1, 1, 1, 1], "{by:?}: each read goes once");
        assert_eq!(shown(&rt), Some(Stdio::Form), "{by:?}: picked at first");
        for key in [keys::STDIO, keys::HTTP, keys::PROGRAM_NAME, keys::PASTE] {
            assert!(enabled(&rt, key), "{by:?}: {key} is never greyed");
        }
        // Away and back, still before any answer.
        by.press(&mut rt, keys::HTTP);
        assert_eq!(shown(&rt), None);
        by.press(&mut rt, keys::STDIO);
        assert_eq!(shown(&rt), Some(Stdio::Form));
        type_into(&mut rt, keys::PROGRAM_NAME, "Notes index");
        type_into(&mut rt, keys::PROGRAM, "notes-index");
        assert!(shows(&rt, words::READING), "{by:?}: the sandbox");
        assert!(shows(&rt, form::CHECKING_NAMES), "{by:?}: the names");
        assert!(!enabled(&rt, keys::CONTINUE), "{by:?}: Continue waits");
        // The adapter hasn't checked the computer yet, and says so by leaving
        // the choices out. Its watch brings the answer.
        answer_list(&mut rt, &with_choices(None));
        assert_eq!(asked(&rt, "connectors.watch"), 1);
        assert!(shows(&rt, choices::UNCHECKED), "{by:?}");
        answer(&mut rt, "connections.overview", overview(Vec::new()));
        answer_settings(&mut rt, Some(show_of(&[])));
        assert!(!shows(&rt, form::CHECKING_NAMES), "{by:?}");
        assert!(!enabled(&rt, keys::CONTINUE), "{by:?}: no sandbox to give");
        rt.update(|s, _| reads::changed_for_test(s));
        settle(&mut rt);
        assert!(shows(&rt, words::READING), "{by:?}: it is read again");
        answer_list(&mut rt, RECORDED);
        assert!(enabled(&rt, keys::CONTINUE), "{by:?}: everything answered");
        to_review(&mut rt, by);
        only_read(&rt);
    }
}

#[test]
fn a_service_connections_that_does_not_answer_holds_only_continue_back() {
    let mut rt = program_window();
    open(&mut rt);
    settle(&mut rt);
    answer_list(&mut rt, RECORDED);
    answer_settings(&mut rt, Some(show_of(&[])));
    answer(&mut rt, "connections.overview", lost());
    assert!(shows(&rt, form::NAMES_UNCHECKED));
    assert!(!enabled(&rt, keys::CONTINUE));
    press(&mut rt, keys::HTTP);
    assert!(enabled(&rt, keys::CONTINUE), "HTTP needs no read");
}

#[test]
fn every_opening_reads_again_and_closing_ends_the_watch() {
    let mut rt = on_form(By::Pointer);
    assert!(Shown::peek(&rt.state.program_reads).watching());
    rt.update(crate::dialog::close);
    settle(&mut rt);
    assert!(!Shown::peek(&rt.state.program_reads).watching());
    let before = counts(&rt);
    // An event the watch had already sent reads nothing with no dialog open.
    rt.update(|s, _| reads::changed_for_test(s));
    settle(&mut rt);
    assert_eq!(counts(&rt), before);
    open(&mut rt);
    settle(&mut rt);
    assert_eq!(counts(&rt), before.map(|count| count + 1));
    assert!(shows(&rt, words::READING), "the old answers are gone");
    // Switching the type reads nothing again.
    answer_all(&mut rt);
    press(&mut rt, keys::HTTP);
    press(&mut rt, keys::STDIO);
    settle(&mut rt);
    assert_eq!(counts(&rt), before.map(|count| count + 1));
    only_read(&rt);
}

#[test]
fn each_event_of_the_watch_reads_the_list_once_and_the_newest_read_wins() {
    let mut rt = on_form(By::Pointer);
    let before = counts(&rt);
    for reads in 1..=2 {
        rt.update(|s, _| reads::changed_for_test(s));
        settle(&mut rt);
        assert_eq!(lists(), before[0] + reads);
    }
    assert_eq!(counts(&rt)[1..], before[1..], "only the list is read again");
    // The older read answers first, and is passed over.
    answer_list(&mut rt, NO_SANDBOX);
    assert!(
        program(&rt)
            .form
            .offered()
            .available(Access::FoldersInternet)
    );
    let one = with_choices(Some(json!([
        choice("full", None),
        choice("folders_internet", None),
        choice("folders_offline", Some(Some("bubblewrap_missing"))),
    ])));
    answer_list(&mut rt, &one);
    let offered = program(&rt).form.offered();
    assert!(offered.available(Access::FoldersInternet));
    assert!(!offered.available(Access::FoldersOffline));
}

#[test]
fn a_new_link_sends_every_read_again_and_hears_nothing_from_the_old_one() {
    let mut rt = filled();
    rt.update(|s, _| reads::changed_for_test(s));
    settle(&mut rt);
    let before = counts(&rt);
    // Without a link nothing is read, and nothing can be reviewed.
    relink(&mut rt, None);
    assert_eq!(counts(&rt), before);
    assert!(!program(&rt).may_review());
    assert!(!Shown::peek(&rt.state.program_reads).watching());
    relink(&mut rt, Some(2));
    assert_eq!(counts(&rt), before.map(|count| count + 1));
    // The list read on the first link answers only now: nobody hears it.
    answer_list(&mut rt, NO_SANDBOX);
    assert!(program(&rt).form.offered().choices().is_none());
    assert_eq!(asked(&rt, "connectors.watch"), 1);
    answer_all(&mut rt);
    assert_eq!(asked(&rt, "connectors.watch"), 2);
    assert!(program(&rt).may_review(), "what was typed is still there");
    assert_eq!(program(&rt).form.name(), "Notes index");
}

#[test]
fn a_read_that_failed_says_so_and_try_again_sends_only_that_one() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = filled();
        // The list.
        rt.update(|s, _| reads::changed_for_test(s));
        settle(&mut rt);
        answer(&mut rt, LIST, lost());
        assert!(shows(&rt, choices::UNCHECKED), "{by:?}");
        assert!(!program(&rt).may_review(), "{by:?}");
        let before = counts(&rt);
        by.press(&mut rt, keys::TRY_SANDBOXES);
        settle(&mut rt);
        assert_eq!(
            counts(&rt),
            [before[0] + 1, before[1], before[2], before[3]]
        );
        assert!(!shows(&rt, choices::UNCHECKED), "{by:?}: it may mend");
        answer_list(&mut rt, RECORDED);
        assert!(program(&rt).may_review(), "{by:?}");

        // The names in use: both reads fail, then one of them again.
        relink(&mut rt, Some(2));
        answer_list(&mut rt, RECORDED);
        answer_status(&mut rt, Some("stamped"));
        answer_settings(&mut rt, None);
        answer(&mut rt, "connections.overview", lost());
        assert!(shows(&rt, form::NAMES_UNCHECKED), "{by:?}");
        assert!(!program(&rt).may_review(), "{by:?}");
        let before = counts(&rt);
        by.press(&mut rt, keys::TRY_NAMES);
        settle(&mut rt);
        assert_eq!(
            counts(&rt),
            [before[0], before[1] + 1, before[2] + 1, before[3]]
        );
        answer_settings(&mut rt, Some(show_of(&[])));
        answer(&mut rt, "connections.overview", lost());
        assert!(shows(&rt, form::NAMES_UNCHECKED), "{by:?}");
        by.press(&mut rt, keys::TRY_NAMES);
        settle(&mut rt);
        assert_eq!(
            counts(&rt),
            [before[0], before[1] + 1, before[2] + 2, before[3]],
            "{by:?}: the settings had answered"
        );
        answer(&mut rt, "connections.overview", overview(Vec::new()));
        assert!(!shows(&rt, form::NAMES_UNCHECKED), "{by:?}");
        assert!(program(&rt).may_review(), "{by:?}");
        only_read(&rt);
    }
}

#[test]
fn a_taken_name_is_refused_from_the_settings_and_from_the_overview() {
    let mut rt = program_window();
    open(&mut rt);
    settle(&mut rt);
    answer_list(&mut rt, RECORDED);
    answer_status(&mut rt, Some("stamped"));
    answer_settings(&mut rt, Some(show_of(&["notes-index"])));
    // The row's package is what a program named Team docs would get.
    let row = row(ID, URL, "active");
    answer(&mut rt, "connections.overview", overview(vec![row]));
    type_into(&mut rt, keys::PROGRAM, "tool");
    for (name, taken) in [("Notes index", true), ("TeamDocs", true), ("Notes", false)] {
        retype(&mut rt, keys::PROGRAM_NAME, name);
        leave_field(&mut rt);
        assert_eq!(shows(&rt, NAME_IN_USE), taken, "{name}");
        assert_eq!(program(&rt).may_review(), !taken, "{name}");
    }
}

#[test]
fn a_window_a_script_drives_reads_nothing_and_opens_no_picker() {
    let mut rt = program_window();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    open(&mut rt);
    settle(&mut rt);
    assert_eq!(counts(&rt), [0; 4]);
    assert!(!enabled(&rt, keys::CONTINUE));

    let mut rt = filled();
    rt.update(|s, _| s.windows.first_mut().gate.look_only());
    let before = counts(&rt);
    rt.update(|s, _| reads::changed_for_test(s));
    settle(&mut rt);
    press(&mut rt, keys::CHOOSE_FOLDER);
    assert!(rt.file_dialog().is_none(), "no folder picker");
    press(&mut rt, keys::OPEN_FILE);
    assert!(rt.file_dialog().is_none(), "no file chooser");
    assert_eq!(counts(&rt), before);
}
