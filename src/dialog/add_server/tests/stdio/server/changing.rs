//! Opening the change of a sandbox, what stops it, and the one plan and one
//! apply that a press on Apply and restart sends.

use super::*;

#[test]
fn the_page_opens_over_a_fresh_read_and_one_press_sends_one_plan_and_one_apply() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = side();
        let reads = read(&rt);
        let button = change_key(pane(&rt));
        by.press(&mut rt, &button);
        wait(&mut rt, "the dialog opens", |rt| {
            opened(rt).is_some_and(|opened| opened.server.is_some())
        });
        settle(&mut rt);
        assert_eq!(read(&rt), [reads[0], reads[1] + 1, reads[2]], "{by:?}");
        assert!(shows(&rt, rules::CHOOSE_TITLE));
        assert!(!on(&rt, keys::SANDBOX_DONE), "the page waits for the read");
        assert!(element(&rt, &keys::sandbox(Access::Full)).is_none());
        // The read finds a newer generation of the settings.
        let now = settings(GENERATION + 3, &online(), &json!({}));
        answer_show(&mut rt, Some(now));
        wait(&mut rt, "the picked sandbox takes the keyboard", |rt| {
            focused(rt) == Some(keys::sandbox(Access::FoldersInternet))
        });
        assert!(shows(&rt, choices::NO_BROWSER), "said once");
        assert!(!on(&rt, keys::SANDBOX_DONE), "nothing changed yet");

        by.press(&mut rt, &keys::sandbox(Access::FoldersOffline));
        by.press(&mut rt, keys::SANDBOX_DONE);
        wait(&mut rt, "the review shows", |rt| {
            rect_of(rt, keys::APPLY_SANDBOX).is_some()
        });
        assert_eq!(focused(&rt).as_deref(), Some(keys::BACK));
        assert!(shows(&rt, rules::REVIEW_TITLE));
        nothing_written(&rt);
        for words in [
            "notes-index --local",
            FOLDER,
            ONLINE,
            OFFLINE,
            "Off. The program can\u{2019}t connect to the internet.",
        ] {
            assert!(shows(&rt, words), "{by:?}: {words}");
        }
        let line = element(&rt, "add-server-next").and_then(|e| e.text);
        let line = line.expect("the review's last line");
        assert!(
            line.starts_with("This turns off internet access and restarts the server on"),
            "{line}"
        );
        assert!(!line.contains("will ask you"), "it promises nothing");

        by.press(&mut rt, keys::APPLY_SANDBOX);
        settle(&mut rt);
        assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 0), "{by:?}");
        assert_eq!(
            edits_asked(&rt),
            (
                [("mcp-stdio-adapter".to_owned(), GENERATION + 3)].into(),
                vec![
                    (
                        "/servers/notes/access".to_owned(),
                        Some(json!("folders_offline"))
                    ),
                    (
                        "/servers/notes/folders".to_owned(),
                        Some(json!([FOLDER, JOURNAL]))
                    ),
                ]
            )
        );
        assert!(shows(&rt, APPLYING) && !shows(&rt, safety::waiting()));
        assert!(element(&rt, keys::BACK).is_none(), "no way back meanwhile");
        let plan = plan_of(&rt, &online(), &json!({}));
        answer_sandbox_plan(&mut rt, Planned::Plans(vec![plan]));
        assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0), "{by:?}");
        assert!(shows(&rt, safety::waiting()), "{by:?}: this computer asks");
        answer_sandbox_apply(&mut rt, Answer::Applied(GENERATION + 4));
        assert!(opened(&rt).is_none(), "{by:?}: the dialog closes");
        assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0), "{by:?}");

        // The settings are read again; the adapter's row stays the current
        // one until it has loaded them.
        let offline = entry("folders_offline", &[FOLDER, JOURNAL]);
        answer_show(
            &mut rt,
            Some(settings(GENERATION + 4, &offline, &json!({}))),
        );
        assert!(shows(&rt, ONLINE) && shows(&rt, rules::NOT_LOADED));
        assert!(!on(&rt, &change_key(pane(&rt))));
        event(&mut rt);
        answer_list(&mut rt, &list_with("folders_offline", &[FOLDER, JOURNAL]));
        assert!(shows(&rt, OFFLINE) && !shows(&rt, rules::NOT_LOADED));
        assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0));
    }
}

#[test]
fn a_change_that_allows_more_says_this_computer_asks_only_where_approval_is_on() {
    for (stamped, line) in [
        (
            true,
            "This computer asks you to verify it\u{2019}s you. The server will then restart without a sandbox.",
        ),
        (false, "The server will restart without a sandbox."),
    ] {
        let mut rt = open_change(&json!({ "stamped": stamped }));
        press(&mut rt, &keys::sandbox(Access::Full));
        press(&mut rt, keys::SANDBOX_DONE);
        settle(&mut rt);
        assert_eq!(
            element(&rt, "add-server-next")
                .and_then(|e| e.text)
                .as_deref(),
            Some(line)
        );
        assert!(shows(&rt, choices::NO_SANDBOX));
        assert!(!shows(&rt, choices::NO_BROWSER), "it can open the browser");
        press(&mut rt, keys::APPLY_SANDBOX);
        settle(&mut rt);
        assert_eq!(
            edits_asked(&rt).1,
            [
                ("/servers/notes/access".to_owned(), Some(json!("full"))),
                ("/servers/notes/folders".to_owned(), None),
            ],
            "every other member stays"
        );
        let plan = plan_of(&rt, &online(), &json!({ "unstamped": !stamped }));
        answer_sandbox_plan(&mut rt, Planned::Plans(vec![plan]));
        assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0));
        assert_eq!(shows(&rt, safety::waiting()), stamped);
        assert_eq!(shows(&rt, APPLYING), !stamped);
    }
}

/// The plan alone says whether this computer asks about a narrowing.
#[test]
fn the_waiting_page_of_a_narrowing_says_that_this_computer_asks_as_the_plan_does() {
    for (more, asks) in [
        (json!({}), true),
        (json!({ "tightening_only": true }), false),
        (json!({ "unstamped": true }), false),
    ] {
        let mut rt = applying(&more);
        assert_eq!(sent_so_far(&rt), writes(0, 1, 1, 0), "{more}");
        assert_eq!(shows(&rt, safety::waiting()), asks, "{more}");
        answer_sandbox_apply(&mut rt, Answer::Declined);
        assert!(shows(&rt, safety::DECLINED));
        assert!(on(&rt, keys::APPLY_SANDBOX), "a fresh press may go");
    }
}

#[test]
fn a_plan_that_makes_anything_else_is_discarded_and_never_applied() {
    let widening = |rt: &mut Runtime<App>| {
        press(rt, &keys::sandbox(Access::Full));
        press(rt, keys::SANDBOX_DONE);
        settle(rt);
        press(rt, keys::APPLY_SANDBOX);
        settle(rt);
    };
    // One that allows more, yet claims that nobody has to be asked.
    let mut rt = open_change(&json!({}));
    widening(&mut rt);
    let plan = plan_of(&rt, &online(), &json!({ "tightening_only": true }));
    answer_sandbox_plan(&mut rt, Planned::Plans(vec![plan]));
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 1));
    assert!(shows(&rt, settings_words::PLAN_MISMATCH));

    // One for another entry than the settings hold.
    let mut rt = open_change(&json!({}));
    widening(&mut rt);
    let other = entry("folders_offline", &[JOURNAL]);
    let plan = plan_of(&rt, &other, &json!({}));
    answer_sandbox_plan(&mut rt, Planned::Plans(vec![plan]));
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 1));
    assert!(on(&rt, keys::APPLY_SANDBOX), "the person may press again");
    assert_eq!(
        sent_so_far(&rt),
        writes(0, 1, 0, 1),
        "and nothing goes by itself"
    );
}

/// What stops the change where the program's working folder is outside: from
/// no sandbox to one without a folder, and removing the folder that holds it.
#[test]
fn a_working_folder_outside_the_sandbox_sends_nothing_until_a_folder_holds_it() {
    let full = entry("full", &[]);
    let mut rt = side_with(
        &list_with("full", &[]),
        settings(GENERATION, &full, &json!({})),
    );
    let button = change_key(pane(&rt));
    press(&mut rt, &button);
    settle(&mut rt);
    answer_show(&mut rt, Some(settings(GENERATION, &full, &json!({}))));
    assert!(!shows(&rt, form::OUTSIDE));
    press(&mut rt, &keys::sandbox(Access::FoldersInternet));
    settle(&mut rt);
    assert!(shows(&rt, form::OUTSIDE), "no folder at all");
    assert!(shows(&rt, FOLDER), "the working folder is named");
    assert!(!on(&rt, keys::SANDBOX_DONE));
    nothing_written(&rt);
    // Picking no sandbox again is no change.
    press(&mut rt, &keys::sandbox(Access::Full));
    settle(&mut rt);
    assert!(!shows(&rt, form::OUTSIDE) && !on(&rt, keys::SANDBOX_DONE));

    let mut rt = open_change(&json!({}));
    press(&mut rt, &keys::remove_folder(FOLDER));
    settle(&mut rt);
    assert_eq!(focused(&rt), Some(keys::remove_folder(JOURNAL)));
    assert!(shows(&rt, form::OUTSIDE));
    assert!(!on(&rt, keys::SANDBOX_DONE));
    // A folder typed above it holds it. Done adds it first.
    type_into(&mut rt, keys::FOLDER_PATH, "/Users/sam/Projects");
    assert!(on(&rt, keys::SANDBOX_DONE));
    press(&mut rt, keys::SANDBOX_DONE);
    settle(&mut rt);
    assert!(rect_of(&rt, keys::APPLY_SANDBOX).is_some());
    nothing_written(&rt);
    // Back keeps the pick.
    press(&mut rt, keys::BACK);
    settle(&mut rt);
    assert!(element(&rt, &keys::remove_folder("/Users/sam/Projects")).is_some());
    // A path that can't be a folder keeps the page open and says why.
    type_into(&mut rt, keys::FOLDER_PATH, "../notes");
    press(&mut rt, keys::SANDBOX_DONE);
    settle(&mut rt);
    assert!(shows(&rt, form::FOLDER_RULE));
    assert!(rect_of(&rt, keys::APPLY_SANDBOX).is_none());
    nothing_written(&rt);
}

#[test]
fn a_press_held_while_the_entry_changes_sends_nothing() {
    // The entry is another by the time the press lands.
    let mut rt = on_review();
    let held = super::super::super::super::stdio::server::as_drawn(&rt.state)
        .expect("Apply and restart can be pressed");
    event(&mut rt);
    let mut other = online();
    other["idle_ttl_ms"] = json!(30_000);
    answer_show(&mut rt, Some(settings(GENERATION + 1, &other, &json!({}))));
    rt.update(|s, tx| held(s, tx));
    settle(&mut rt);
    nothing_written(&rt);
    assert!(
        on(&rt, keys::APPLY_SANDBOX),
        "the review is of the new entry"
    );

    // It changes while the plan is on its way: nothing is applied.
    press(&mut rt, keys::APPLY_SANDBOX);
    settle(&mut rt);
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 0));
    let plan = plan_of(&rt, &other, &json!({}));
    event(&mut rt);
    let mut newer = other.clone();
    newer["args"] = json!(["--local", "--verbose"]);
    answer_show(&mut rt, Some(settings(GENERATION + 2, &newer, &json!({}))));
    answer_sandbox_plan(&mut rt, Planned::Plans(vec![plan]));
    assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 1));
    assert!(shows(&rt, settings_words::PLAN_BASE_CHANGED));

    // Subconscious itself says that the settings changed: they are read
    // again, and nothing is planned again.
    press(&mut rt, keys::APPLY_SANDBOX);
    settle(&mut rt);
    let before = read(&rt);
    answer_sandbox_plan(&mut rt, Planned::Changed);
    assert_eq!(read(&rt), [before[0], before[1] + 1, before[2]]);
    assert_eq!(sent_so_far(&rt), writes(0, 2, 0, 1));
}

#[test]
fn a_sandbox_that_stops_being_offered_holds_the_press_back() {
    let mut rt = on_review();
    let gone = with_choices(Some(json!([
        choice("folders_internet", None),
        choice("folders_offline", Some(Some("bubblewrap_missing"))),
        choice("full", None),
    ])));
    event(&mut rt);
    answer_list(&mut rt, &gone);
    assert!(!on(&rt, keys::APPLY_SANDBOX));
    let words = choices::unavailable(Some("bubblewrap_missing"));
    assert!(shows(&rt, words));
    press(&mut rt, keys::BACK);
    settle(&mut rt);
    assert_eq!(picked_access(&rt), Some(Access::FoldersOffline), "it stays");
    assert!(shows(&rt, words) && !on(&rt, keys::SANDBOX_DONE));
    nothing_written(&rt);
}

/// The Safety level page and this change never write at the same time.
#[test]
fn the_change_and_the_safety_level_wait_for_each_other() {
    let mut rt = on_review();
    rt.update(|s, _| super::super::saving::start_a_level_change(s));
    settle(&mut rt);
    assert!(shows(&rt, rules::LEVEL_CHANGING));
    assert!(!on(&rt, keys::APPLY_SANDBOX));
    drop(rt);

    let mut rt = applying(&json!({}));
    assert!(rt.state.data.settings_safety.program_saving());
    answer_sandbox_apply(&mut rt, Answer::Declined);
    assert!(!rt.state.data.settings_safety.program_saving());
}

/// A second window takes the change over with what was picked, and nothing of
/// the press the first one made.
#[test]
fn a_second_window_takes_the_change_without_its_press() {
    for pressed in [false, true] {
        let mut rt = on_review();
        if pressed {
            press(&mut rt, keys::APPLY_SANDBOX);
            settle(&mut rt);
        }
        rt.update(|s, _| {
            s.open_test_window(B);
            let now = crate::gate::now(s);
            *s.windows.get_mut(Some(B)).gate = Gate::settled(now);
        });
        let open = |rt: &mut Runtime<App>, raised| {
            one_holder::answer_raises(raised);
            rt.set_window_key(Some(B));
            rt.update(|s, tx| super::super::super::super::stdio::server::open(s, ID, tx));
            rt.set_window_key(None);
            settle(rt);
        };
        open(&mut rt, Activation::Activated);
        assert!(
            opened(&rt).is_some() && in_b(&rt).is_none(),
            "brought forward"
        );
        open(&mut rt, Activation::Denied);
        assert!(opened(&rt).is_none(), "one window at most shows it");
        let moved = in_b(&rt).and_then(|opened| opened.server.as_ref());
        assert!(
            !moved.expect("it moved").reviewing(),
            "no review of the old"
        );
        assert_eq!(picked_access(&rt), Some(Access::FoldersOffline));
        if pressed {
            // The old window's plan is dropped, and its press isn't gone on
            // with here.
            let plan = plan_of(&rt, &online(), &json!({}));
            answer_sandbox_plan(&mut rt, Planned::Plans(vec![plan]));
            assert_eq!(sent_so_far(&rt), writes(0, 1, 0, 1));
            assert_eq!(source::sides(&rt.state).progress(), Progress::Idle);
        } else {
            nothing_written(&rt);
        }
    }
}
