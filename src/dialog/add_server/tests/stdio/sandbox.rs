//! The sandbox page: a copy until Done, folders picked and typed, and a
//! sandbox that stops being offered.

use super::*;

fn picked(rt: &Runtime<App>) -> Option<Access> {
    program(rt).form.sandbox().picked()
}

fn folders(rt: &Runtime<App>) -> Vec<String> {
    program(rt).form.sandbox().folders().to_vec()
}

fn escape(rt: &mut Runtime<App>) {
    key(rt, Key::Escape);
    settle(rt);
}

#[test]
fn nothing_changes_until_done() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = filled();
        for leave in ["cancel", "escape", "escape from a field", "done"] {
            by.press(&mut rt, keys::CHANGE_SANDBOX);
            wait(&mut rt, "the picked sandbox takes the keyboard", |rt| {
                focused(rt) == Some(keys::sandbox(Access::FoldersInternet))
            });
            assert!(shows(&rt, words::SANDBOX_TITLE));
            assert!(shows(&rt, choices::NO_BROWSER), "said once");
            by.press(&mut rt, &keys::sandbox(Access::FoldersOffline));
            match leave {
                "cancel" => by.press(&mut rt, keys::SANDBOX_CANCEL),
                "escape" => escape(&mut rt),
                "escape from a field" => {
                    type_into(&mut rt, keys::FOLDER_PATH, NOTES);
                    escape(&mut rt);
                }
                _ => by.press(&mut rt, keys::SANDBOX_DONE),
            }
            settle(&mut rt);
            assert_eq!(shown(&rt), Some(Stdio::Form), "{by:?} {leave}");
            assert_eq!(focused(&rt).as_deref(), Some(keys::CHANGE_SANDBOX));
            let now = if leave == "done" {
                Access::FoldersOffline
            } else {
                Access::FoldersInternet
            };
            assert_eq!(picked(&rt), Some(now), "{by:?} {leave}");
        }
        assert_eq!(program(&rt).form.name(), "Notes index");
        // On the form itself Escape closes the dialog.
        escape(&mut rt);
        assert!(opened(&rt).is_none());
        only_read(&rt);
    }
}

#[test]
fn folders_are_picked_or_typed_and_kept_once() {
    for by in [By::Pointer, By::Keyboard] {
        let mut rt = filled();
        by.press(&mut rt, keys::CHANGE_SANDBOX);
        assert!(shows(&rt, choices::NO_FOLDERS));
        // Picked in the system's picker.
        by.press(&mut rt, keys::ADD_FOLDER);
        let (kind, _) = rt.file_dialog().expect("the folder picker opens");
        assert_eq!(kind, FileDialogKind::Folder);
        rt.resolve_file_dialog(Some(NOTES.into())).unwrap();
        wait(&mut rt, "the picked folder", |rt| shows(rt, NOTES));
        // Typed: a path that can't be a folder stays in its field.
        type_into(&mut rt, keys::FOLDER_PATH, "~/Journal");
        by.press(&mut rt, keys::ADD_TYPED);
        assert!(shows(&rt, form::FOLDER_RULE), "{by:?}");
        assert!(!unseen(&rt, "~/Journal"), "{by:?}: it stays to be mended");
        by.press(&mut rt, keys::SANDBOX_DONE);
        assert_eq!(shown(&rt), Some(Stdio::Sandbox), "{by:?}: Done waits too");
        retype(&mut rt, keys::FOLDER_PATH, "/home/ada/Journal");
        assert!(!shows(&rt, form::FOLDER_RULE), "{by:?}");
        // Return in the field adds, and leaves the field ready for another.
        key(&mut rt, Key::Enter);
        settle(&mut rt);
        assert!(shows(&rt, "/home/ada/Journal"), "{by:?}");
        assert_eq!(focused(&rt).as_deref(), Some(keys::FOLDER_PATH));
        // The same folder again, by another spelling, is kept once.
        type_into(&mut rt, keys::FOLDER_PATH, "/home/ada/Notes/");
        by.press(&mut rt, keys::ADD_TYPED);
        // One typed and not added yet goes with Done.
        type_into(&mut rt, keys::FOLDER_PATH, "/home/ada/Letters");
        let journal = keys::remove_folder("/home/ada/Journal");
        by.press(&mut rt, &journal);
        assert_eq!(focused(&rt).as_deref(), Some(keys::ADD_FOLDER));
        by.press(&mut rt, keys::SANDBOX_DONE);
        settle(&mut rt);
        assert_eq!(folders(&rt), [NOTES, "/home/ada/Letters"], "{by:?}");
    }
}

#[test]
fn a_folder_picked_for_a_page_that_was_left_goes_nowhere() {
    let mut rt = filled();
    press(&mut rt, keys::CHANGE_SANDBOX);
    press(&mut rt, keys::ADD_FOLDER);
    press(&mut rt, keys::SANDBOX_CANCEL);
    press(&mut rt, keys::CHANGE_SANDBOX);
    rt.resolve_file_dialog(Some(NOTES.into())).unwrap();
    settle(&mut rt);
    assert!(shows(&rt, choices::NO_FOLDERS));
}

#[test]
fn a_working_folder_outside_the_folders_is_refused() {
    let mut rt = filled();
    type_into(&mut rt, keys::WORKING_FOLDER, "/home/ada/Notes2");
    assert!(shows(&rt, choices::TEMPORARY_FOLDER), "it isn't used yet");
    assert!(program(&rt).may_review());
    press(&mut rt, keys::CHANGE_SANDBOX);
    type_into(&mut rt, keys::FOLDER_PATH, NOTES);
    press(&mut rt, keys::SANDBOX_DONE);
    settle(&mut rt);
    assert!(shows(&rt, form::OUTSIDE));
    assert!(!program(&rt).may_review());
    retype(&mut rt, keys::WORKING_FOLDER, "/home/ada/Notes/today");
    assert!(!shows(&rt, form::OUTSIDE));
    assert!(program(&rt).may_review());
}

#[test]
fn a_picked_sandbox_that_goes_away_stays_picked_until_the_person_picks() {
    let mut rt = filled();
    rt.update(|s, _| reads::changed_for_test(s));
    settle(&mut rt);
    answer_list(&mut rt, NO_SANDBOX);
    assert_eq!(picked(&rt), Some(Access::FoldersInternet), "never changed");
    assert!(shows(&rt, choices::RUNS_AS_YOU), "why it can't be used");
    let reads_all = choices::can_read(Access::FoldersInternet).unwrap();
    assert!(
        !shows(&rt, reads_all),
        "nothing is promised of a sandbox that isn't there"
    );
    assert!(!program(&rt).may_review());
    // The page stays open to the person, though only one is left.
    press(&mut rt, keys::CHANGE_SANDBOX);
    wait(&mut rt, "the one left takes the keyboard", |rt| {
        focused(rt) == Some(keys::sandbox(Access::Full))
    });
    assert!(!shows(&rt, choices::NO_BROWSER), "no limited one to pick");
    let gone = element(&rt, &keys::sandbox(Access::FoldersInternet)).unwrap();
    assert!(gone.disabled && !gone.focusable);
    press(&mut rt, &keys::sandbox(Access::FoldersOffline));
    press(&mut rt, keys::SANDBOX_DONE);
    settle(&mut rt);
    assert_eq!(picked(&rt), Some(Access::FoldersInternet));
    assert!(!program(&rt).may_review());
    press(&mut rt, keys::CHANGE_SANDBOX);
    press(&mut rt, &keys::sandbox(Access::Full));
    press(&mut rt, keys::SANDBOX_DONE);
    settle(&mut rt);
    assert_eq!(picked(&rt), Some(Access::Full));
    assert!(program(&rt).may_review());
}

#[test]
fn a_computer_with_no_sandbox_offers_nothing_to_change() {
    let mut rt = program_window();
    open(&mut rt);
    settle(&mut rt);
    answer_list(&mut rt, NO_SANDBOX);
    answer_settings(&mut rt, Some(show_of(&[])));
    answer(&mut rt, "connections.overview", overview(Vec::new()));
    assert_eq!(picked(&rt), Some(Access::Full));
    assert!(shows(&rt, choices::RUNS_AS_YOU));
    assert!(element(&rt, keys::CHANGE_SANDBOX).is_none());
}

#[test]
fn the_page_names_the_program_and_this_computer_as_far_as_known() {
    use super::super::super::stdio::heading;
    let studio = || Some("Studio".to_owned());
    let both = heading("Notes index", studio());
    assert_eq!(both.as_deref(), Some("Notes index \u{b7} Studio"));
    assert_eq!(heading("Notes index", None).as_deref(), Some("Notes index"));
    assert_eq!(heading("", studio()).as_deref(), Some("Studio"));
    assert_eq!(heading("", None), None);
}
