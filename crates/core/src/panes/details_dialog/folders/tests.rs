use serde_json::Value;

use super::*;
use crate::wire::projects::{self, Write};

const SAMPLES: &str =
    include_str!("../../../../../../fixtures/projects-place-v1/folder-writes.json");

fn answer(case: &str) -> Value {
    serde_json::from_str::<Vec<Value>>(SAMPLES)
        .unwrap()
        .into_iter()
        .find(|row| row["case"] == case)
        .unwrap()["reply"]
        .clone()
}

fn list(case: &str) -> Listing {
    projects::listing(&serde_json::to_vec(&answer(case)).unwrap()).unwrap()
}

#[test]
fn details_folders_fall_back_to_the_first_and_keep_registry_order() {
    let mut held = Folders {
        listing: Reading::Read(list("before-add")),
        ..Default::default()
    };
    let shown = |held: &Folders| {
        let roots = held.project("pj-atlas").unwrap().roots.as_deref().unwrap();
        StartingFolder::find(roots, None)
            .rows(roots)
            .map(|row| (row.path.to_owned(), row.starts()))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        shown(&held),
        [
            ("/fixture/m-atlas".into(), true),
            ("/fixture/z-atlas".into(), false)
        ]
    );
    let roots = held.project("pj-atlas").unwrap().roots.as_deref().unwrap();
    assert_eq!(
        StartingFolder::find(roots, None)
            .row(roots, 0)
            .detail("Atlas"),
        "The first folder of its project, Atlas."
    );
    assert!(
        held.remove("pj-atlas", "/fixture/m-atlas", None).is_none(),
        "the starting folder must never get Remove"
    );
    assert_eq!(
        held.remove("pj-atlas", "/fixture/z-atlas", None),
        Some(Write::remove_root("pj-atlas", "/fixture/z-atlas"))
    );
    assert!(held.remove("pj-atlas", "/fixture/notes", None).is_none());

    held.start_change(true);
    held.finish_change(Ok(Some(list("after-add"))));
    assert_eq!(
        shown(&held),
        [
            ("/fixture/a-atlas".into(), true),
            ("/fixture/m-atlas".into(), false),
            ("/fixture/z-atlas".into(), false),
        ]
    );
    held.start_change(false);
    held.finish_change(Ok(Some(list("after-remove-first"))));
    assert!(
        held.remove("pj-atlas", "/fixture/z-atlas", None).is_none(),
        "the only folder is also the starting folder"
    );
}

#[test]
fn details_folders_protect_the_working_folder_not_the_alphabetical_first() {
    let roots = [
        "/Users/example/Projects/shop-signs",
        "/Users/example/Projects/recipes",
        "/Users/example/Projects/bakery-kitchen",
    ];
    let held = with_roots(&roots);
    let listed = held.project("pj-atlas").unwrap().roots.as_deref().unwrap();
    let working = Some(roots[2]);
    let rows: Vec<_> = StartingFolder::find(listed, working).rows(listed).collect();
    let marked: Vec<_> = rows
        .iter()
        .filter(|row| row.starts())
        .map(|row| row.path)
        .collect();
    assert_eq!(
        marked,
        [roots[2]],
        "the stored working folder must be marked, not the first listed folder"
    );
    assert_eq!(
        rows[2].detail("Bakehouse"),
        "Its chat starts in this folder of Bakehouse."
    );
    for (index, row) in rows.iter().enumerate() {
        let removable = index != 2;
        assert_eq!(row.can_remove(), removable, "{}", row.path);
        assert_eq!(
            held.remove("pj-atlas", row.path, working),
            removable.then(|| Write::remove_root("pj-atlas", row.path))
        );
        if removable {
            assert_eq!(row.detail("Bakehouse"), "It and its workers may work here.");
        }
    }
}

fn with_roots(roots: &[&str]) -> Folders {
    let mut reply = answer("before-add");
    reply["result"]["projects"][0]["roots"] = serde_json::json!(roots);
    Folders {
        listing: Reading::Read(projects::listing(&serde_json::to_vec(&reply).unwrap()).unwrap()),
        ..Default::default()
    }
}

#[test]
fn details_folders_mark_the_deepest_listed_container() {
    let held = with_roots(&["/a/long-folder-name", "/a/b/c", "/a"]);
    let roots = held.project("pj-atlas").unwrap().roots.as_deref().unwrap();
    let working = Some("/a/b/c/session");
    let rows: Vec<_> = StartingFolder::find(roots, working).rows(roots).collect();
    assert_eq!(
        rows.iter().map(Folder::starts).collect::<Vec<_>>(),
        [false, true, false]
    );
    assert_eq!(
        rows[1].detail("Atlas"),
        "Its chat starts inside this folder of Atlas."
    );
    assert!(held.remove("pj-atlas", "/a/b/c", working).is_none());
    assert_eq!(
        held.remove("pj-atlas", "/a", working),
        Some(Write::remove_root("pj-atlas", "/a"))
    );
}

#[test]
fn details_folders_compare_components_not_text_prefixes() {
    let roots = ["/a/b".into(), "/a".into()];
    let starts = StartingFolder::find(&roots, Some("/a/bc"));
    assert!(!starts.row(&roots, 0).starts());
    assert!(starts.row(&roots, 1).starts());
}

#[test]
fn details_folders_protect_none_when_the_chat_starts_elsewhere() {
    let held = with_roots(&["/a/b"]);
    let roots = held.project("pj-atlas").unwrap().roots.as_deref().unwrap();
    let working = Some("/elsewhere");
    let row = StartingFolder::find(roots, working).row(roots, 0);
    assert!(!row.starts());
    assert_eq!(row.detail("Atlas"), "It and its workers may work here.");
    assert!(row.can_remove());
    assert_eq!(
        held.remove("pj-atlas", row.path, working),
        Some(Write::remove_root("pj-atlas", row.path))
    );
}

#[test]
fn details_folders_each_refusal_has_plain_words() {
    let registry = list("before-add");
    for (case, expected) in [
        (
            "add-root-owned-folder",
            "That folder belongs to Field Notes.",
        ),
        ("add-root-missing-folder", "This folder couldn’t be found."),
        (
            "add-root-stale",
            "Something changed in the meantime. Check it and try again.",
        ),
        (
            "add_root-cancel",
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        (
            "add_root-cant-show",
            "This computer can’t ask you to verify it’s you, so nothing was changed.",
        ),
        (
            "add_root-timeout",
            "Verifying it\u{2019}s you didn\u{2019}t complete, so nothing was changed.",
        ),
        ("remove-last", "The project must keep at least one folder."),
    ] {
        let error =
            subc_client_rs::CallError::Module(serde_json::from_value(answer(case)).unwrap());
        let failure = Write::add_root("pj-atlas", "/fixture/notes")
            .accept(Err(error))
            .unwrap_err();
        assert_eq!(refusal(&failure, Some(&registry)), expected, "{case}");
    }
    for owner in [None, Some("unlisted-project".into())] {
        assert_eq!(
            refusal(&Failure::RootConflict(owner), Some(&registry)),
            "That folder belongs to another project."
        );
    }
}

#[test]
fn details_folders_keeps_the_last_read_but_disables_writes_when_refresh_fails() {
    let mut held = Folders {
        listing: Reading::Read(list("before-add")),
        ..Default::default()
    };
    assert!(held.pick("pj-atlas", "/fixture/a-atlas".into()));
    held.start_change(true);
    assert!(held.add("pj-atlas").is_none());
    held.finish_change(Ok(None));
    assert_eq!(
        held.project("pj-atlas")
            .unwrap()
            .roots
            .as_ref()
            .unwrap()
            .len(),
        2
    );
    assert!(!held.can_pick("pj-atlas"));
    assert!(held.remove("pj-atlas", "/fixture/z-atlas", None).is_none());
    assert_eq!(held.notice().as_deref(), Some(FAILED));
}
