use serde_json::Value;

use super::*;
use crate::panes::details_dialog::folders::{FAILED, REMOVING};
use crate::wire::projects::{self, Listing};

fn recorded(sample: &str, index: usize) -> Resolution {
    let rows: Vec<Value> = serde_json::from_str(sample).unwrap();
    projects::resolution(&serde_json::to_vec(&rows[index]["reply"]).unwrap()).unwrap()
}

fn resolve_json(index: usize) -> Resolution {
    recorded(fixture!("project-resolve-v1/resolve.json"), index)
}

fn roots(paths: &[&str]) -> Vec<String> {
    paths.iter().map(|path| (*path).to_owned()).collect()
}

fn read<'a>(project: &'a str, path: &'a str) -> Working<'a> {
    Working::Read {
        project: Some(project),
        path: Some(path),
    }
}

/// Each row's path, whether it is marked as the start, and whether it may
/// be removed.
fn rows(check: &StartCheck, roots: &[String]) -> Vec<(String, bool, bool)> {
    check
        .rows(roots)
        .map(|row| (row.path.to_owned(), row.starts(), row.can_remove()))
        .collect()
}

fn verified(roots: &[String], project: &str, working: &str, found: Resolution) -> StartCheck {
    StartCheck::of(
        roots,
        project,
        read(project, working),
        Some(&Reading::Read(found)),
    )
}

#[test]
fn a_working_subfolder_protects_the_folder_the_holder_walked_to() {
    // The recorded nested case: a subfolder resolves by walking up to the
    // registered checkout.
    let listed = roots(&["/fixture/root-checkout", "/fixture/notes"]);
    let check = verified(
        &listed,
        "pj-resolve-root",
        "/fixture/root-checkout/subfolder",
        resolve_json(1),
    );
    assert_eq!(
        rows(&check, &listed),
        [
            ("/fixture/root-checkout".into(), true, false),
            ("/fixture/notes".into(), false, true),
        ]
    );
    assert_eq!(
        check.row(&listed, 0).detail("Atlas"),
        "Its chat starts inside this folder of Atlas."
    );
    assert!(!check.removable(&listed, "/fixture/root-checkout"));
    assert!(check.removable(&listed, "/fixture/notes"));
    // Only an exact listed entry is ever removable.
    assert!(!check.removable(&listed, "/fixture/notes/"));
}

#[test]
fn the_matched_folder_itself_is_the_start_in_this_folder() {
    let listed = roots(&["/fixture/notes", "/fixture/root-checkout"]);
    let check = verified(
        &listed,
        "pj-resolve-root",
        "/fixture/root-checkout",
        resolve_json(0),
    );
    assert_eq!(
        rows(&check, &listed),
        [
            ("/fixture/notes".into(), false, true),
            ("/fixture/root-checkout".into(), true, false),
        ]
    );
    assert_eq!(
        check.row(&listed, 1).detail("Atlas"),
        "Its chat starts in this folder of Atlas."
    );
}

#[test]
fn a_worktree_protects_its_checkout_without_marking_it_as_the_start() {
    let listed = roots(&["/fixture/root-checkout", "/fixture/notes"]);
    let check = verified(
        &listed,
        "pj-resolve-root",
        "/fixture/external-worktree",
        resolve_json(2),
    );
    assert_eq!(
        rows(&check, &listed),
        [
            ("/fixture/root-checkout".into(), false, false),
            ("/fixture/notes".into(), false, true),
        ]
    );
    assert!(check.row(&listed, 0).protected());
}

#[test]
fn a_contained_worktree_protects_both_itself_and_its_source_checkout() {
    let found = recorded(fixture!("project-resolve-v1/resolve-root-records.json"), 4);
    assert_eq!(found.via, Some(ResolveVia::Containment));
    let listed = roots(&[
        "/fixture/remotes-checkout",
        "/fixture/attached-worktrees/retired-worktree",
        "/fixture/elsewhere",
    ]);
    let check = verified(
        &listed,
        "pj-remotes-root",
        "/fixture/attached-worktrees/retired-worktree",
        found,
    );
    // One start, and every folder it depends on kept.
    assert_eq!(
        rows(&check, &listed),
        [
            ("/fixture/remotes-checkout".into(), false, false),
            (
                "/fixture/attached-worktrees/retired-worktree".into(),
                true,
                false
            ),
            ("/fixture/elsewhere".into(), false, true),
        ]
    );
}

fn synthetic(project: &str, canonical: &str, matched: &str) -> Resolution {
    Resolution {
        project_id: Some(project.into()),
        gone: Some(false),
        canonical_root: Some(canonical.into()),
        via: Some(ResolveVia::Walk),
        matched_root: Some(matched.into()),
        source_root: None,
        worktree_of: None,
    }
}

#[test]
fn paths_of_any_system_are_compared_as_the_holder_spells_them() {
    // A Windows holder seen from any computer, with spaces and accents.
    let listed = roots(&[r"C:\Work\Café Atlas", r"D:\Notes"]);
    let found = synthetic("pj-win", r"C:\Work\Café Atlas\src", r"C:\Work\Café Atlas");
    let check = verified(&listed, "pj-win", r"C:\Work\Café Atlas\src", found);
    assert_eq!(
        rows(&check, &listed),
        [
            (r"C:\Work\Café Atlas".into(), true, false),
            (r"D:\Notes".into(), false, true),
        ]
    );
    // The same folder spelled another way names no listed entry: nothing is
    // folded or normalized here, so nothing may be removed.
    let found = synthetic("pj-win", r"c:\work\café atlas\src", r"c:\work\café atlas");
    let check = verified(&listed, "pj-win", r"c:\work\café atlas\src", found);
    assert_eq!(check, StartCheck::Unverified);
    assert!(
        rows(&check, &listed)
            .iter()
            .all(|(_, start, removable)| !start && !removable)
    );
}

#[test]
fn only_an_absolute_path_is_ever_resolved() {
    for path in [
        "/",
        "/home/ada/Atlas",
        "/home/ada/Café Atlas",
        r"C:\Work\Atlas",
        "C:/Work/Atlas",
        r"z:\",
    ] {
        assert!(absolute(path), "{path}");
    }
    for path in [
        "",
        "Atlas",
        "Atlas/src",
        "./Atlas",
        "~/Atlas",
        "//server/share",
        r"\\server\share",
        r"\\?\C:\Work",
        r"\\.\pipe\x",
        r"\Work",
        "C:",
        "C:Work",
        "1:/Work",
    ] {
        assert!(!absolute(path), "{path}");
        let listed = roots(&["/fixture/root-checkout"]);
        let check = StartCheck::of(
            &listed,
            "pj-resolve-root",
            read("pj-resolve-root", path),
            Some(&Reading::Read(resolve_json(1))),
        );
        assert_eq!(check, StartCheck::Unverified, "{path}");
    }
}

#[test]
fn no_folder_is_removable_without_a_trustworthy_answer() {
    let listed = roots(&["/fixture/root-checkout", "/fixture/notes"]);
    let project = "pj-resolve-root";
    let working = "/fixture/root-checkout/subfolder";
    let nothing_removable = |check: &StartCheck| {
        rows(check, &listed)
            .iter()
            .all(|(_, start, removable)| !start && !removable)
    };
    let found = |resolution: Resolution| Some(Reading::Read(resolution));
    let mut cases: Vec<(&str, Working<'_>, Option<Reading<Resolution>>, StartCheck)> = vec![
        (
            "details unread",
            Working::Unread,
            found(resolve_json(1)),
            StartCheck::Pending,
        ),
        (
            "details failed",
            Working::Failed,
            found(resolve_json(1)),
            StartCheck::Unverified,
        ),
        (
            "details of another project",
            read("pj-other", working),
            found(resolve_json(1)),
            StartCheck::Unverified,
        ),
        (
            "no starting path",
            Working::Read {
                project: Some(project),
                path: None,
            },
            found(resolve_json(1)),
            StartCheck::Unverified,
        ),
        (
            "not asked yet",
            read(project, working),
            None,
            StartCheck::Pending,
        ),
        (
            "on its way",
            read(project, working),
            Some(Reading::InFlight),
            StartCheck::Pending,
        ),
        (
            "refused or unreadable",
            read(project, working),
            Some(Reading::Failed),
            StartCheck::Unverified,
        ),
    ];
    let mut wrong = |what: &'static str, edit: fn(&mut Resolution)| {
        let mut resolution = resolve_json(1);
        edit(&mut resolution);
        cases.push((
            what,
            read(project, working),
            found(resolution),
            StartCheck::Unverified,
        ));
    };
    wrong("another project", |r| {
        r.project_id = Some("pj-other".into())
    });
    wrong("no project", |r| r.project_id = None);
    wrong("gone", |r| r.gone = Some(true));
    wrong("gone unknown", |r| r.gone = None);
    wrong("implicit", |r| r.via = Some(ResolveVia::Implicit));
    wrong("an unknown way", |r| r.via = Some(ResolveVia::Unknown));
    wrong("no way", |r| r.via = None);
    wrong("no canonical path", |r| r.canonical_root = None);
    wrong("no evidence", |r| r.matched_root = None);
    wrong("an unlisted match", |r| {
        r.matched_root = Some("/fixture/root-checkout/subfolder".into())
    });
    for (what, working, resolution, expected) in cases {
        let check = StartCheck::of(&listed, project, working, resolution.as_ref());
        assert_eq!(check, expected, "{what}");
        assert!(nothing_removable(&check), "{what}");
    }

    // The recorded implicit and gone answers, and the recorded refusal,
    // which can't be read as a resolution at all.
    let implicit = resolve_json(3);
    assert_eq!(implicit.via, Some(ResolveVia::Implicit));
    let check = StartCheck::of(
        &roots(&["/fixture/implicit-folder"]),
        "pj-implicit1-30f9d5fcd6aa4ef2",
        read("pj-implicit1-30f9d5fcd6aa4ef2", "/fixture/implicit-folder"),
        Some(&Reading::Read(implicit)),
    );
    assert_eq!(check, StartCheck::Unverified);
    let gone = resolve_json(4);
    assert_eq!(gone.gone, Some(true));
    let check = StartCheck::of(
        &roots(&["/fixture/gone-checkout"]),
        "pj-gone-root",
        read("pj-gone-root", "/fixture/gone-checkout"),
        Some(&Reading::Read(gone)),
    );
    assert_eq!(check, StartCheck::Unverified);
    let rows: Vec<Value> =
        serde_json::from_str(fixture!("project-resolve-v1/resolve.json")).unwrap();
    assert!(projects::resolution(&serde_json::to_vec(&rows[5]["reply"]).unwrap()).is_err());
}

fn asked(binding: u64, working: &str, roots: &[&str]) -> Asked {
    Asked {
        binding,
        project: "pj-resolve-root".into(),
        working: working.into(),
        roots: self::roots(roots),
    }
}

#[test]
fn a_resolution_counts_only_for_what_it_was_asked_for() {
    let mut held = Folders::default();
    let first = asked(
        1,
        "/fixture/root-checkout/subfolder",
        &["/fixture/root-checkout"],
    );
    assert!(held.resolution(&first.question()).is_none());
    let request = held.start_resolving(first.clone()).expect("asked");
    assert_eq!(held.start_resolving(first.clone()), None, "asked once");
    assert_eq!(held.resolve_request(), Some(request));
    assert!(held.finish_resolving(request, Ok(resolve_json(1))));
    assert!(matches!(
        held.resolution(&first.question()),
        Some(Reading::Read(_))
    ));
    // Another binding, starting path or list is another question.
    for stale in [
        asked(
            2,
            "/fixture/root-checkout/subfolder",
            &["/fixture/root-checkout"],
        ),
        asked(1, "/fixture/root-checkout", &["/fixture/root-checkout"]),
        asked(
            1,
            "/fixture/root-checkout/subfolder",
            &["/fixture/root-checkout", "/fixture/notes"],
        ),
        Asked {
            project: "pj-other".into(),
            ..first.clone()
        },
    ] {
        assert!(held.resolution(&stale.question()).is_none(), "{stale:?}");
    }
    // A repeated answer doesn't land again.
    assert!(!held.finish_resolving(request, Err(())));
    assert!(held.resolve_again());
    assert!(held.resolution(&first.question()).is_none());
}

#[test]
fn an_answer_to_an_earlier_request_never_completes_a_later_one() {
    const PROJECT: &str = "pj-resolve-root";
    const IN_CHECKOUT: &str = "/fixture/root-checkout/subfolder";
    const IN_NOTES: &str = "/fixture/notes/deeper";
    let paths = ["/fixture/root-checkout", "/fixture/notes"];
    let listed = roots(&paths);
    let removable = |held: &Folders, working: &str, root: &str| {
        let question = asked(1, working, &paths);
        StartCheck::of(
            &listed,
            PROJECT,
            read(PROJECT, working),
            held.resolution(&question.question()),
        )
        .removable(&listed, root)
    };
    // The start moves from inside the checkout to inside the notes folder
    // on the same binding, and the second question goes before the first
    // is answered.
    let (a, b) = (asked(1, IN_CHECKOUT, &paths), asked(1, IN_NOTES, &paths));
    let to_notes = synthetic(PROJECT, IN_NOTES, "/fixture/notes");
    let mut held = Folders::default();
    let first = held.start_resolving(a.clone()).unwrap();
    let second = held.start_resolving(b.clone()).unwrap();
    assert_ne!(first, second);

    // The obsolete answer first: neither it nor a failure of it lands, and
    // nothing is removable while the current request is out.
    assert!(!held.finish_resolving(first, Ok(resolve_json(1))));
    assert!(!held.finish_resolving(first, Err(())));
    assert_eq!(held.resolution(&b.question()), Some(&Reading::InFlight));
    for root in paths {
        assert!(!removable(&held, IN_NOTES, root), "{root}");
    }

    // The current answer, then the obsolete one late.
    assert!(held.finish_resolving(second, Ok(to_notes.clone())));
    assert!(!held.finish_resolving(first, Ok(resolve_json(1))));
    assert!(!removable(&held, IN_NOTES, "/fixture/notes"));
    assert!(removable(&held, IN_NOTES, "/fixture/root-checkout"));

    // Back to the first path: a fresh request, which no earlier answer
    // completes, not even the one to the same question.
    let third = held.start_resolving(a.clone()).unwrap();
    assert!(third != first && third != second);
    assert!(!held.finish_resolving(first, Ok(resolve_json(1))));
    assert!(!held.finish_resolving(second, Ok(to_notes)));
    assert_eq!(held.resolution(&a.question()), Some(&Reading::InFlight));
    assert!(held.finish_resolving(third, Ok(resolve_json(1))));
    assert!(!removable(&held, IN_CHECKOUT, "/fixture/root-checkout"));
    assert!(removable(&held, IN_CHECKOUT, "/fixture/notes"));
}

fn listing(roots: &[&str]) -> Listing {
    projects::listing(
        serde_json::to_vec(&serde_json::json!({"result": {"projects": [{
            "projectId": "pj-resolve-root", "name": "Atlas", "roots": roots,
        }]}}))
        .unwrap()
        .as_slice(),
    )
    .unwrap()
}

fn origin() -> ComputerLink {
    ComputerLink {
        pair: super::super::super::remote_actions::Pair {
            member: "box-workshop".into(),
            fingerprint: "fp-workshop".into(),
            pairing_id: None,
        },
        generation: 3,
    }
}

fn removal(root: &str, attempt: &str) -> Removal {
    Removal {
        root: root.into(),
        at: origin(),
        attempt: attempt.into(),
    }
}

#[test]
fn a_removal_is_read_again_where_it_went_before_another_is_offered() {
    let mut held = Folders::default();
    assert!(held.start_reading_there());
    held.listing.finish::<()>(Ok(listing(&["/a", "/b"])));
    assert!(held.available_there());

    held.start_removal(removal("/b", "first"));
    assert_eq!(held.removing().map(|held| held.root.as_str()), Some("/b"));
    assert!(!held.available_there());
    assert_eq!(held.notice().as_deref(), Some(REMOVING));

    // Only the answer to the removal on its way counts.
    assert!(!held.removal_answered("another", false));
    // A lost answer: the list is read again at the computer it went to,
    // and nothing else is offered until that read lands.
    assert!(held.removal_answered("first", true));
    assert_eq!(held.refresh().map(|refresh| &refresh.at), Some(&origin()));
    assert!(!held.available_there());
    assert!(held.start_refresh());
    assert!(!held.start_refresh(), "read once");
    held.finish_refresh(Err(()));
    assert!(!held.available_there());
    assert_eq!(held.refresh_unread(), Some(&origin()));
    assert_eq!(held.notice().as_deref(), Some(FAILED));
    assert!(!held.start_refresh(), "only Check again reads it again");
    assert!(held.refresh_again());
    assert!(held.start_refresh());
    held.finish_refresh(Ok(listing(&["/a"])));
    assert!(held.available_there());
    assert!(held.refresh_unread().is_none());
    assert_eq!(
        held.project("pj-resolve-root").unwrap().roots.as_deref(),
        Some(&["/a".to_owned()][..])
    );
    // It keeps the words of a change that may not have been made.
    assert_eq!(
        held.notice().as_deref(),
        Some(super::super::super::UNANSWERED)
    );

    // A refusal says so, and nothing is read again.
    held.start_removal(removal("/a", "second"));
    assert!(held.removal_refused(
        "second",
        &Refusal {
            code: "last_root".into(),
            detail: None,
        }
    ));
    assert!(held.refresh().is_none());
    assert_eq!(
        held.notice().as_deref(),
        Some("The project must keep at least one folder.")
    );
    // A removal that never left changes nothing.
    held.start_removal(removal("/a", "third"));
    assert!(held.removal_unsent("third"));
    assert!(held.available_there());
}

#[test]
fn another_connection_forgets_what_the_holder_said() {
    let mut held = Folders::default();
    assert!(held.start_reading_there());
    held.listing.finish::<()>(Ok(listing(&["/a", "/b"])));
    assert!(
        held.start_resolving(asked(1, "/a/x", &["/a", "/b"]))
            .is_some()
    );
    held.start_removal(removal("/b", "first"));
    held.forget_there();
    assert!(!held.listed_there());
    assert!(matches!(held.listing, Reading::Queued));
    assert!(
        held.resolution(&asked(1, "/a/x", &["/a", "/b"]).question())
            .is_none()
    );
    assert!(held.removing().is_none());
    assert!(held.notice().is_none());
    // Its answer, landing late, changes nothing.
    assert!(!held.removal_answered("first", false));
    assert!(held.refresh().is_none());
}

fn addition(root: &str, attempt: &str) -> Addition {
    Addition {
        root: root.into(),
        at: origin(),
        attempt: attempt.into(),
    }
}

#[test]
fn an_addition_holds_every_other_change_and_is_read_again_where_it_went() {
    use crate::panes::details_dialog::folders::ADDING;
    let mut held = Folders::default();
    assert!(held.start_reading_there());
    held.listing.finish::<()>(Ok(listing(&["/a"])));
    held.start_addition(addition("/b", "first"));
    assert_eq!(held.adding().map(|held| held.root.as_str()), Some("/b"));
    assert!(!held.available_there());
    assert_eq!(held.notice().as_deref(), Some(ADDING));
    // Only the answer to the addition on its way counts, and a removal's
    // answer never settles it.
    assert!(!held.addition_answered("another", false));
    assert!(!held.removal_answered("first", false));
    assert!(held.addition_answered("first", true));
    assert!(held.adding().is_none());
    assert_eq!(held.refresh().map(|refresh| &refresh.at), Some(&origin()));
    assert!(held.refresh().is_some_and(|refresh| refresh.lost));
    assert!(!held.available_there());
    assert!(held.start_refresh());
    held.finish_refresh(Ok(listing(&["/a", "/b"])));
    assert!(held.available_there());
    assert_eq!(
        held.notice().as_deref(),
        Some(super::super::super::UNANSWERED)
    );

    // A refusal the picker shows itself isn't kept by the row; one whose
    // picker has closed is.
    held.start_addition(addition("/c", "second"));
    let conflict = Failure::RootConflict(None);
    assert!(held.addition_ended("second", Some(conflict.clone()), false));
    assert!(held.notice().is_none());
    assert!(held.available_there());
    held.start_addition(addition("/c", "third"));
    assert!(held.addition_ended("third", Some(conflict), true));
    assert_eq!(
        held.notice().as_deref(),
        Some("That folder belongs to another project.")
    );
    // Another connection drops one on its way.
    held.start_addition(addition("/c", "fourth"));
    held.forget_there();
    assert!(held.adding().is_none());
    assert!(!held.addition_answered("fourth", false));
    assert!(held.refresh().is_none());
}
