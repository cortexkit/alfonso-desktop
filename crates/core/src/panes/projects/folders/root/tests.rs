use serde_json::json;

use super::*;

fn listing(root: serde_json::Value) -> Listing {
    let workspace = json!({"workspaceId": "wk-studio", "name": "Bakehouse", "root": root});
    serde_json::from_value(json!({"workspaces": [workspace], "projects": []})).unwrap()
}

fn without_root() -> Listing {
    serde_json::from_value(json!({
        "workspaces": [{"workspaceId": "wk-studio", "name": "Bakehouse"}],
        "projects": [],
    }))
    .unwrap()
}

#[test]
fn project_folders_only_an_explicit_null_is_a_missing_root() {
    let present = listing(json!("/srv/work"));
    assert_eq!(
        Root::in_listing(&present, "wk-studio"),
        Root::Present("/srv/work")
    );
    let missing = listing(json!(null));
    assert_eq!(Root::in_listing(&missing, "wk-studio"), Root::Missing);
    let left_out = without_root();
    assert_eq!(Root::in_listing(&left_out, "wk-studio"), Root::Unknown);
    let blank = listing(json!("  "));
    assert_eq!(Root::in_listing(&blank, "wk-studio"), Root::Unknown);
    assert_eq!(Root::in_listing(&present, "wk-other"), Root::Unknown);
    let unread = Listing::default();
    assert_eq!(Root::in_listing(&unread, "wk-studio"), Root::Unknown);
    let twice: Listing = serde_json::from_value(json!({
        "workspaces": [
            {"workspaceId": "wk-studio", "name": "A", "root": "/a"},
            {"workspaceId": "wk-studio", "name": "B", "root": "/b"},
        ],
    }))
    .unwrap();
    assert_eq!(Root::in_listing(&twice, "wk-studio"), Root::Unknown);
    assert!(Root::Present("/srv/work").authorizes_job());
    assert!(!Root::Missing.authorizes_job());
    assert!(
        !Root::Unknown.authorizes_job(),
        "an unknown root never authorizes a job"
    );
}

#[test]
fn project_folders_add_takes_the_rootless_existing_folder_no_folder_and_new_job_branches() {
    // An existing folder and no folder are added as before, whatever the
    // workspace's folder.
    for root in [Root::Missing, Root::Unknown, Root::Present("/srv/work")] {
        assert_eq!(first(StartWith::ExistingFolder, root), First::Form);
        assert_eq!(first(StartWith::NoFolder, root), First::Form);
    }
    for start in [
        StartWith::NewEmptyFolder,
        StartWith::GithubRepository,
        StartWith::PublicAddress,
    ] {
        assert_eq!(first(start, Root::Present("/srv/work")), First::Job);
        assert_eq!(first(start, Root::Missing), First::Refresh, "rootless");
        assert_eq!(first(start, Root::Unknown), First::Held);
    }
}

#[test]
fn project_folders_the_folder_is_asked_for_only_after_a_fresh_explicit_null() {
    let mut parent = Parent::refresh(7);
    assert!(!parent.take_prompt(), "nothing asked before the fresh read");
    assert_eq!(parent.read(6, Root::Missing), Then::Wait, "an older read");
    assert_eq!(parent.read(7, Root::Missing), Then::Ask);
    assert_eq!(parent.step(), &Step::Choosing);
    assert!(parent.take_prompt(), "asked once");
    assert!(!parent.take_prompt(), "never twice");
    for root in [Root::Present("/srv/work"), Root::Unknown] {
        let mut parent = Parent::refresh(7);
        assert_eq!(parent.read(7, root), Then::Form, "{root:?}");
        assert_eq!(parent.step(), &Step::Back);
        assert!(!parent.take_prompt());
    }
}

#[test]
fn project_folders_the_folder_change_is_reviewed_checked_again_and_sent_once() {
    let mut parent = Parent::refresh(1);
    parent.read(1, Root::Missing);
    assert_eq!(parent.confirm(2), Then::Wait, "nothing chosen yet");
    assert!(parent.chose("/srv/work".into()));
    assert_eq!(
        parent.step(),
        &Step::Review {
            folder: "/srv/work".into()
        }
    );
    assert_eq!(parent.confirm(2), Then::Read { read: 2 });
    assert_eq!(
        parent.read(2, Root::Missing),
        Then::Write {
            folder: "/srv/work".into()
        }
    );
    assert_eq!(parent.read(2, Root::Missing), Then::Wait, "sent once");
    assert_eq!(parent.written(true, 3), Then::Read { read: 3 });
    assert_eq!(parent.written(true, 3), Then::Wait);
    assert_eq!(
        parent.read(3, Root::Present("/srv/work")),
        Then::Form,
        "back to the form, with no Add pressed"
    );
    assert!(!parent.take_prompt(), "and no second prompt");
}

#[test]
fn project_folders_a_folder_that_appeared_before_the_final_check_is_not_written() {
    for root in [Root::Present("/srv/other"), Root::Unknown] {
        let mut parent = Parent::refresh(1);
        parent.read(1, Root::Missing);
        parent.chose("/srv/work".into());
        parent.confirm(2);
        assert_eq!(parent.read(2, root), Then::Form, "{root:?}");
        assert_eq!(parent.step(), &Step::Back);
    }
}

#[test]
fn project_folders_a_folder_that_appeared_while_choosing_ends_the_change_unsent() {
    for root in [Root::Present("/srv/other"), Root::Unknown] {
        let mut parent = Parent::refresh(1);
        parent.read(1, Root::Missing);
        assert_eq!(parent.listed(Root::Missing), Then::Wait);
        assert_eq!(parent.listed(root), Then::Form, "{root:?}");
        assert!(
            !parent.chose("/srv/work".into()),
            "the picker's answer is dropped"
        );
        assert_eq!(parent.confirm(2), Then::Wait);
    }
}

#[test]
fn project_folders_a_refused_folder_change_is_not_sent_again_and_cancel_undoes_nothing() {
    let mut parent = Parent::refresh(1);
    parent.read(1, Root::Missing);
    parent.chose("/srv/work".into());
    parent.confirm(2);
    parent.read(2, Root::Missing);
    assert_eq!(parent.written(false, 3), Then::Wait);
    assert_eq!(parent.step(), &Step::Choosing);
    assert!(!parent.take_prompt(), "not asked again on its own");
    assert_eq!(parent.cancel(), Then::Form);
    assert_eq!(parent.step(), &Step::Back);
}

#[test]
fn project_folders_the_folder_is_asked_for_with_its_note() {
    let note = ask("Bakehouse", "Studio");
    assert_eq!(note.title, "Choose a folder for Bakehouse on Studio");
    assert_eq!(
        note.body.as_deref(),
        Some(
            "New project folders will go inside it. This saves the workspace folder even if you cancel this project."
        )
    );
    assert_eq!(NO_FOLDER_SELECTED, "No folder selected");
    assert_eq!(CHOOSE_FIRST, "Choose a workspace folder first.");
}
