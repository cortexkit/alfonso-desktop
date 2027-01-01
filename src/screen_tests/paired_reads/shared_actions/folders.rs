//! The Folders row of an Alfonso the workshop holds: the workshop's own
//! folders, read over the pairing; Remove only on a folder the Alfonso's
//! start doesn't depend on, as the workshop's details, list and resolution
//! of the starting path show together; and a removal sent there once, with
//! the list read again where it went.
//!
//! The removal's answers are the recorded paired ones. The list and the
//! resolution are recorded replies, kept whole (their result envelope and
//! every member), with this test's project and folder paths put in.

use alfonso_core::panes::details_dialog::window::Part;
use rune::{Key, KeyEvent, Mods, accesskit::Role};

use super::*;

const FIRST: &str = "/holder/first";
const SECOND: &str = "/holder/second";
/// Where the Alfonso's chat starts: inside `FIRST`.
const STARTS_AT: &str = "/holder/first/src";
const FOLDER_WRITES: &str = include_str!("../../../../fixtures/paired-app-actions-v1/folders.json");
const ENUMERATE: &str = include_str!("../../../../fixtures/project-resolve-v1/enumerate.json");
const RESOLVE: &str = include_str!("../../../../fixtures/project-resolve-v1/resolve.json");
const DETAILS: &str = include_str!("../../../../fixtures/agent-details-v2/broca-work.json");
/// The recorded removal of `SECOND` from `PROJECT`, confirmed.
const REMOVED: usize = 5;

/// The workshop's list, in the recorded shape, holding `PROJECT` with
/// `roots`, or no project at all.
fn listing(roots: Option<&[&str]>) -> Vec<u8> {
    let mut reply = json_of(ENUMERATE)[0]["reply"].clone();
    let mut project = reply["result"]["projects"][0].clone();
    project["projectId"] = json!(PROJECT);
    project["name"] = json!("Atlas");
    project["roots"] = json!(roots);
    project["rootRecords"] = json!([]);
    reply["result"]["projects"] = match roots {
        Some(_) => json!([project]),
        None => json!([]),
    };
    bytes(&reply)
}

/// The recorded resolution of a subfolder, walked up to `matched`.
fn walked(working: &str, matched: &str) -> Vec<u8> {
    let mut reply = json_of(RESOLVE)[1]["reply"].clone();
    assert_eq!(reply["result"]["via"], "walk");
    reply["result"]["projectId"] = json!(PROJECT);
    reply["result"]["canonicalRoot"] = json!(working);
    reply["result"]["matchedRoot"] = json!(matched);
    bytes(&reply)
}

/// The workshop's details of the Alfonso, in `project`, starting at `path`.
fn details_reply(project: &str, path: Option<&str>) -> Vec<u8> {
    let mut reply = naming_a_model(json_of(DETAILS)["reply"].clone());
    reply["result"]["project"] = json!({"id": project, "name": "Atlas", "working_root": path});
    bytes(&reply)
}

/// The workshop as these tests start it: its details start the Alfonso in
/// `STARTS_AT`, it lists `FIRST` and `SECOND`, resolves the start to
/// `FIRST`, and confirms a removal of `SECOND`.
fn workshop_replies(workshop: &Recorder) {
    workshop.replace_reply_when(
        "agent.details",
        json!({}),
        &details_reply(PROJECT, Some(STARTS_AT)),
    );
    workshop.reply(ProjectsEnumerate.name(), listing(Some(&[FIRST, SECOND])));
    workshop.reply_when(
        ProjectResolve.name(),
        json!({"canonicalRoot": STARTS_AT}),
        walked(STARTS_AT, FIRST),
    );
    workshop.reply_when(
        ProjectRemoveRoot.name(),
        json!({"root": SECOND}),
        recorded_reply(FOLDER_WRITES, REMOVED),
    );
}

/// The window with the Alfonso's details open, its outcomes going to the
/// dialog; `prepare` changes the workshop's replies and `before_open` runs
/// just before the dialog opens.
fn folders_on_workshop(
    offers: &[Op],
    prepare: impl FnOnce(&Recorder),
    before_open: impl FnOnce(&mut Paired, &Recorder),
) -> (Paired, Arc<Recorder>) {
    let (mut w, workshop) = on_workshop_with(
        Some(offers),
        Some(ready()),
        |workshop| {
            workshop_replies(workshop);
            prepare(workshop);
        },
        |w, workshop| {
            w.rt.update(|s, _| s.data.agent_dialogs.held_details_replies = None);
            before_open(w, workshop);
        },
    );
    turn_to(&mut w, None, Part::Folders);
    crate::gate::take_attempted();
    crate::gate::take_authorized();
    (w, workshop.clone())
}

/// The button spoken as `label`: whether it can act; none when it isn't
/// drawn.
fn button(rt: &Runtime<App>, label: &str) -> Option<bool> {
    rt.accessibility_tree()
        .nodes
        .into_iter()
        .find(|(_, node)| node.role() == Role::Button && node.label() == Some(label))
        .map(|(_, node)| !node.is_disabled())
}

fn remove_button(rt: &Runtime<App>, root: &str) -> Option<bool> {
    button(rt, &format!("Remove {root}"))
}

fn asked_of(workshop: &Recorder, op: Op) -> Vec<Value> {
    workshop
        .asked()
        .into_iter()
        .filter(|asked| asked.method == op.name())
        .map(|asked| asked.params)
        .collect()
}

/// Whether every Remove the row draws is disabled, and no row is marked as
/// the start.
fn nothing_removable(rt: &Runtime<App>) -> bool {
    [FIRST, SECOND]
        .iter()
        .all(|root| remove_button(rt, root) != Some(true))
        && !drawn(rt, alfonso_core::panes::details_dialog::window::STARTS)
}

fn press_enter_on(w: &mut Paired, key: &str) {
    w.rt.update(|_, tx| tx.focus(key, true));
    crate::screen_tests::settle(&mut w.rt, 2);
    w.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    crate::screen_tests::settle(&mut w.rt, 2);
}

fn verified(rt: &Runtime<App>) -> bool {
    remove_button(rt, SECOND) == Some(true)
}

#[test]
fn a_removal_goes_once_to_the_holder_and_its_list_is_read_again_there() {
    let (mut w, workshop) = folders_on_workshop(DETAILS_OFFERS, |_| {}, |_, _| {});
    w.until("Remove on the second folder", verified);
    // The start is shown with the existing words; its folder has no Remove.
    assert!(drawn(&w.rt, "Its chat starts inside this folder of Atlas."));
    assert_eq!(remove_button(&w.rt, FIRST), None);
    // The starting path went to the workshop exactly as its details gave it.
    assert_eq!(
        asked_of(&workshop, ProjectResolve),
        [json!({"canonicalRoot": STARTS_AT})]
    );
    // Add folder… opens the workshop's own folder picker, and says
    // nothing more while it can.
    let add =
        w.rt.accessibility_tree()
            .nodes
            .into_iter()
            .find(|(_, node)| node.role() == Role::Button && node.label() == Some("Add folder…"))
            .expect("the Add button")
            .1;
    assert!(!add.is_disabled());
    assert_eq!(add.description(), None);

    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &listing(Some(&[FIRST])),
    );
    press_enter_on(&mut w, &format!("details-folder-remove-{SECOND}"));
    w.until("the list read again without the folder", |rt| {
        !drawn(rt, SECOND) && drawn(rt, FIRST)
    });
    w.idle();
    assert_eq!(
        asked_of(&workshop, ProjectRemoveRoot),
        [json!({"projectId": PROJECT, "root": SECOND})]
    );
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 1);
    // Read once before and once after, at the workshop; nothing here.
    assert_eq!(asked_of(&workshop, ProjectsEnumerate).len(), 2);
    for op in [ProjectsEnumerate, ProjectResolve, ProjectRemoveRoot] {
        assert!(
            !w.here.asked().iter().any(|asked| asked.method == op.name()),
            "{} was asked of this computer",
            op.name()
        );
    }
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1, "one press, one change");
    assert_eq!(authorized[0].kind, ProjectRemoveRoot.name());
    assert!(
        authorized[0].target.contains(WORKSHOP),
        "{:?}",
        authorized[0]
    );
    assert!(!drawn(&w.rt, "Removing the folder…"));
}

#[test]
fn the_start_is_checked_in_either_order_before_any_folder_can_be_removed() {
    // The list answers after the details.
    let (mut w, workshop) =
        folders_on_workshop(DETAILS_OFFERS, |_| {}, |_, workshop| workshop.hold());
    w.until("the list asked of the workshop", |_| {
        !asked_of(&workshop, ProjectsEnumerate).is_empty()
    });
    w.idle();
    assert!(drawn(&w.rt, "Reading its project folders…"));
    assert!(asked_of(&workshop, ProjectResolve).is_empty());
    assert!(nothing_removable(&w.rt));
    workshop.answer();
    w.until("Remove on the second folder", verified);
    assert_eq!(asked_of(&workshop, ProjectResolve).len(), 1);
    drop((w, workshop));

    // The details answer after the list.
    let held = Arc::new(Mutex::new(None));
    let kept = held.clone();
    let (mut w, workshop) = folders_on_workshop(
        DETAILS_OFFERS,
        |_| {},
        move |w, _| {
            let agent = w.agent.clone();
            w.rt.update(move |s, _| {
                *kept.lock().unwrap() = s.data.details.by_agent.remove(&agent);
            });
        },
    );
    w.until("the list", |rt| drawn(rt, SECOND));
    w.idle();
    assert!(asked_of(&workshop, ProjectResolve).is_empty());
    assert!(nothing_removable(&w.rt));
    // Still reading: nothing says the start couldn't be checked.
    assert!(!drawn(&w.rt, "Couldn’t check where it starts."));
    let agent = w.agent.clone();
    let details = held.lock().unwrap().take().expect("the workshop's details");
    w.rt.update(move |s, _| {
        s.data.details.by_agent.insert(agent, details);
    });
    w.until("Remove on the second folder", verified);
    assert_eq!(asked_of(&workshop, ProjectResolve).len(), 1);
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
}

/// A refusal frame as the workshop's module sends one.
fn refusal(code: &str) -> Vec<u8> {
    bytes(&json!({"code": code, "message": code, "detail": null}))
}

#[test]
fn a_failed_read_keeps_every_removal_off_until_check_again_reads_it() {
    // The list itself.
    let (mut w, workshop) = folders_on_workshop(
        DETAILS_OFFERS,
        |workshop| {
            workshop.replace_with_refusal(ProjectsEnumerate.name(), json!({}), &refusal("busy"));
        },
        |_, _| {},
    );
    w.until("the list's failure", |rt| {
        drawn(rt, "The folders can’t be read right now.")
    });
    assert!(nothing_removable(&w.rt));
    assert!(asked_of(&workshop, ProjectResolve).is_empty());
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &listing(Some(&[FIRST, SECOND])),
    );
    press_enter_on(&mut w, "details-folder-again");
    w.until("Remove on the second folder", verified);
    drop((w, workshop));

    // The resolution: the recorded refusal of a resolve.
    let refused = bytes(&json_of(RESOLVE)[5]["reply"]);
    let (mut w, workshop) = folders_on_workshop(
        DETAILS_OFFERS,
        |workshop| {
            workshop.replace_with_refusal(
                ProjectResolve.name(),
                json!({"canonicalRoot": STARTS_AT}),
                &refused,
            );
        },
        |_, _| {},
    );
    w.until("the start unchecked", |rt| {
        drawn(rt, "Couldn’t check where it starts.")
    });
    assert!(nothing_removable(&w.rt));
    assert_eq!(remove_button(&w.rt, SECOND), Some(false));
    workshop.replace_reply_when(
        ProjectResolve.name(),
        json!({"canonicalRoot": STARTS_AT}),
        &walked(STARTS_AT, FIRST),
    );
    press_enter_on(&mut w, "details-folder-again");
    w.until("Remove on the second folder", verified);
    assert!(!drawn(&w.rt, "Couldn’t check where it starts."));
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
}

#[test]
fn waiting_controls_folders_check_read() {
    use crate::test_support::waiting::observe;

    let (mut w, workshop) = folders_on_workshop(
        DETAILS_OFFERS,
        |workshop| {
            workshop.replace_with_refusal(ProjectsEnumerate.name(), json!({}), &refusal("busy"));
        },
        |_, _| {},
    );
    w.until("the list’s failure", |rt| {
        drawn(rt, "The folders can’t be read right now.")
    });
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &listing(Some(&[FIRST, SECOND])),
    );
    let key = "details-folder-again";
    let resume = workshop.pause_reply(ProjectsEnumerate.name());
    w.rt.update(|_, tx| crate::ui::focus(tx, key));
    w.idle();
    let seen = observe(
        &mut w.rt,
        key,
        |_| asked_of(&workshop, ProjectsEnumerate).len() == 2,
        |_| resume.send(()).unwrap(),
        verified,
    );
    let moved = seen.while_waiting();
    assert!(moved.is_empty(), "{moved:?}");
    assert!(seen.waits_with_focus(), "{:?}", seen.focus_problem());
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
}

#[test]
fn waiting_controls_folders_remove() {
    use crate::test_support::waiting::observe;

    for lost in [false, true] {
        let (mut w, workshop) = folders_on_workshop(DETAILS_OFFERS, |_| {}, |_, _| {});
        w.until("Remove on the second folder", verified);
        if lost {
            workshop.replace_answer(
                ProjectRemoveRoot.name(),
                json!({"root": SECOND}),
                Err(PairedError::Failed(PairedFailure::TimedOut)),
            );
        }
        workshop.replace_reply_when(
            ProjectsEnumerate.name(),
            json!({}),
            &listing(Some(if lost { &[FIRST, SECOND] } else { &[FIRST] })),
        );
        let resume = workshop.pause_reply(ProjectRemoveRoot.name());
        let key = format!("details-folder-remove-{SECOND}");
        w.rt.update(|_, tx| crate::ui::focus(tx, &key));
        w.idle();
        let seen = observe(
            &mut w.rt,
            &key,
            |_| writes(&workshop, ProjectRemoveRoot) == 1,
            |_| resume.send(()).unwrap(),
            |rt| {
                if lost {
                    drawn(rt, "The change may not have been made.") && verified(rt)
                } else {
                    asked_of(&workshop, ProjectsEnumerate).len() == 2 && !drawn(rt, SECOND)
                }
            },
        );
        let moved = seen.while_waiting_at(&[&key, "details-folders-row", "details-folder-notice"]);
        assert!(moved.is_empty(), "lost={lost}: {moved:?}");
        assert!(
            seen.waits_with_focus(),
            "lost={lost}: {:?}",
            seen.focus_problem()
        );
        assert_eq!(writes(&workshop, ProjectRemoveRoot), 1);
    }
}

#[test]
fn another_project_a_relative_start_or_an_untrusted_answer_removes_nothing() {
    type Case = (&'static str, Vec<u8>, Option<Vec<u8>>);
    let implicit = {
        let mut reply = json_of(RESOLVE)[3]["reply"].clone();
        reply["result"]["projectId"] = json!(PROJECT);
        bytes(&reply)
    };
    let gone = {
        let mut reply = json_of(RESOLVE)[4]["reply"].clone();
        reply["result"]["projectId"] = json!(PROJECT);
        reply["result"]["matchedRoot"] = json!(FIRST);
        bytes(&reply)
    };
    let cases: Vec<Case> = vec![
        (
            "details of another project",
            details_reply("pj-other", Some(STARTS_AT)),
            None,
        ),
        ("no starting path", details_reply(PROJECT, None), None),
        (
            "a relative starting path",
            details_reply(PROJECT, Some("holder/first/src")),
            None,
        ),
        (
            "an implicit project",
            details_reply(PROJECT, Some(STARTS_AT)),
            Some(implicit),
        ),
        (
            "a gone project",
            details_reply(PROJECT, Some(STARTS_AT)),
            Some(gone),
        ),
        (
            "an unlisted match",
            details_reply(PROJECT, Some(STARTS_AT)),
            Some(walked(STARTS_AT, "/holder/elsewhere")),
        ),
    ];
    for (what, details, resolution) in cases {
        let resolves = resolution.is_some();
        let (mut w, workshop) = folders_on_workshop(
            DETAILS_OFFERS,
            move |workshop| {
                workshop.replace_reply_when("agent.details", json!({}), &details);
                if let Some(resolution) = resolution {
                    workshop.replace_reply_when(
                        ProjectResolve.name(),
                        json!({"canonicalRoot": STARTS_AT}),
                        &resolution,
                    );
                }
            },
            |_, _| {},
        );
        w.until(what, |rt| drawn(rt, "Couldn’t check where it starts."));
        w.idle();
        assert!(nothing_removable(&w.rt), "{what}");
        assert_eq!(remove_button(&w.rt, SECOND), Some(false), "{what}");
        // Nothing is resolved but an absolute path of the same project.
        assert_eq!(
            asked_of(&workshop, ProjectResolve).len(),
            usize::from(resolves),
            "{what}"
        );
        assert_eq!(writes(&workshop, ProjectRemoveRoot), 0, "{what}");
    }
}

#[test]
fn a_holder_that_doesnt_share_the_resolution_keeps_saying_where_folders_change() {
    let without: Vec<Op> = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| *op != ProjectResolve)
        .collect();
    let (mut w, workshop) = folders_on_workshop(&without, |_| {}, |_, _| {});
    w.until("the row's words", |rt| {
        drawn(rt, "Its folders are on Workshop.")
    });
    w.idle();
    // The words in place of a button are the Folders row's own.
    assert!(
        w.rt.elements()
            .iter()
            .any(|node| { !node.exiting && node.key.as_deref() == Some("details-folders-there") })
    );
    assert!(asked_of(&workshop, ProjectResolve).is_empty());
    assert!(asked_of(&workshop, ProjectsEnumerate).is_empty());
    assert_eq!(remove_button(&w.rt, SECOND), None);
}

#[test]
fn a_lost_removal_keeps_every_removal_off_until_the_holder_lists_the_project_again() {
    let (mut w, workshop) = folders_on_workshop(
        DETAILS_OFFERS,
        |workshop| {
            workshop.replace_answer(
                ProjectRemoveRoot.name(),
                json!({"root": SECOND}),
                Err(PairedError::Failed(PairedFailure::TimedOut)),
            );
        },
        |_, _| {},
    );
    w.until("Remove on the second folder", verified);
    // The list read again leaves the project out: that says nothing of
    // the removal.
    workshop.replace_reply_when(ProjectsEnumerate.name(), json!({}), &listing(None));
    press_enter_on(&mut w, &format!("details-folder-remove-{SECOND}"));
    w.until("the list read again", |_| {
        asked_of(&workshop, ProjectsEnumerate).len() == 2
    });
    w.until("the list without the project", |rt| {
        drawn(rt, "The folders can’t be read right now.")
    });
    let key = ConflictKey::Root {
        holder: holder_pair(&press_review(&w)),
        project: PROJECT.into(),
        root: SECOND.into(),
    };
    let conflict = |w: &Paired| {
        w.rt.state
            .data
            .details_actions
            .in_flight
            .conflict(&key, None)
    };
    assert_eq!(conflict(&w), Conflict::OtherAttempt);

    // Read again, it lists the project with the folder still there: the
    // removal is settled, and Remove comes back.
    workshop.replace_reply_when(
        ProjectsEnumerate.name(),
        json!({}),
        &listing(Some(&[FIRST, SECOND])),
    );
    press_enter_on(&mut w, "details-folder-again");
    w.until("Remove on the second folder again", verified);
    assert_eq!(conflict(&w), Conflict::Clear);
    assert!(drawn(&w.rt, "The change may not have been made."));
    assert_eq!(
        writes(&workshop, ProjectRemoveRoot),
        1,
        "nothing sent again"
    );
}

/// What a press on the dialog would be reviewed against now, with no
/// press spent.
fn press_review(w: &Paired) -> Pressed {
    Pressed {
        review: review(w, window(w, None)),
        action: Action::Remove,
        catalog: lost_catalog(w),
        presence: None,
    }
}

#[test]
fn a_press_drawn_before_a_read_changed_or_the_link_moved_sends_nothing() {
    let (mut w, workshop) = folders_on_workshop(DETAILS_OFFERS, |_| {}, |_, _| {});
    w.until("Remove on the second folder", verified);
    let which = window(&w, None);
    let drawn_on = review(&w, which);
    let press = |w: &mut Paired, drawn_on: &Review<WindowId>| {
        let drawn_on = drawn_on.clone();
        w.rt.update(move |s, tx| details::press_remove(s, tx, SECOND, &drawn_on));
        w.idle();
    };

    // The starting path changed: the resolution no longer answers for it.
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        let (moved, _) =
            alfonso_core::wire::details::details(&details_reply(PROJECT, Some("/holder/second/x")))
                .unwrap();
        s.data.details.by_agent.insert(agent, moved);
    });
    press(&mut w, &drawn_on);
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
    assert!(crate::gate::take_authorized().is_empty());
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        let (back, _) =
            alfonso_core::wire::details::details(&details_reply(PROJECT, Some(STARTS_AT))).unwrap();
        s.data.details.by_agent.insert(agent, back);
    });
    w.until("Remove on the second folder again", verified);

    // The workshop stops sharing the removal.
    let without: Vec<Op> = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| *op != ProjectRemoveRoot)
        .collect();
    workshop.offer(&without);
    w.until("the removal withdrawn", |rt| offered(rt, 2));
    press(&mut w, &drawn_on);
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
    workshop.offer(DETAILS_OFFERS);
    w.until("the removal back", |rt| offered(rt, 3));
    w.until("Remove on the second folder again", verified);

    // A read the removal depends on lapses while it waits to be sent.
    let drawn_on = review(&w, which);
    workshop.hold_changes();
    press(&mut w, &drawn_on);
    w.until("the removal waiting", |_| workshop.changes_waiting() == 1);
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        s.data.details.by_agent.remove(&agent);
    });
    w.idle();
    workshop.release_changes();
    w.idle();
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
    drop(crate::gate::take_authorized());

    // The Alfonso comes back to this computer: the press made for the
    // workshop sends nothing, and nothing of the workshop's list stays.
    let drawn_on = review(&w, which);
    let agent = w.agent.clone();
    w.hold_here(&agent);
    w.until("the Fonso read here", |rt| {
        rt.state.data.away(&agent).is_none()
    });
    press(&mut w, &drawn_on);
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
    assert!(crate::gate::take_authorized().is_empty());
    assert!(!drawn(&w.rt, SECOND));
}

#[test]
fn folders_and_archive_recover_together_when_the_holder_shares_them_again() {
    let without: Vec<Op> = DETAILS_OFFERS
        .iter()
        .copied()
        .filter(|op| !matches!(op, ProjectResolve | AgentArchiveCancel))
        .collect();
    let (mut w, workshop) = folders_on_workshop(&without, |_| {}, |_, _| {});
    let name = w.rt.state.agent(&w.agent).unwrap().name.clone();
    let archive = format!("Archive {name}");
    w.until("both changes unavailable", |rt| {
        drawn(rt, "Change these on Workshop") && drawn(rt, "Archive it on Workshop")
    });
    workshop.offer(DETAILS_OFFERS);
    w.until("both changes back in the same dialog", |rt| {
        offered(rt, 2) && verified(rt) && button(rt, &archive) == Some(true)
    });
    assert_eq!(button(&w.rt, "Add folder…"), Some(true));
    assert!(!drawn(&w.rt, "Change these on Workshop"));
    assert!(!drawn(&w.rt, "Archive it on Workshop"));
    for recorder in [&workshop, &w.here] {
        for op in [ProjectAddRoot, ProjectRemoveRoot, AgentArchive] {
            assert_eq!(writes(recorder, op), 0);
        }
    }
}

#[test]
fn an_unmatched_holder_never_shows_the_local_projects_folders() {
    let mut w = window_with(|s, agent| {
        place_elsewhere(s, agent, &[], (WORKSHOP_BOX, "Workshop"));
        in_project(s, agent);
    });
    let agent = w.agent.clone();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    w.rt.update(|s, _| {
        s.data.decide_for_test(&agent);
        s.data.agent_dialogs.calls = Some(Box::new(move |op, _| {
            seen.lock().unwrap().push(op);
            Ok(if op == ProjectsEnumerate {
                listing(Some(&["/local/only"]))
            } else {
                bytes(&json!({"result":{}}))
            })
        }));
    });
    open_in(&mut w, None);
    turn_to(&mut w, None, Part::Folders);
    w.idle();
    assert!(matches!(
        w.rt.state.data.shown_source(&agent),
        ShownSource::Unavailable(_)
    ));
    let requests = calls.lock().unwrap();
    assert!(
        requests.contains(&ProjectGetPack),
        "the project's shared pack still loads"
    );
    assert!(
        !requests.contains(&ProjectsEnumerate),
        "looked up the local folder list"
    );
    assert!(!requests.contains(&ProjectAddRoot) && !requests.contains(&ProjectRemoveRoot));
    assert!(!drawn(&w.rt, "/local/only"));
    assert_eq!(button(&w.rt, "Add a folder…"), None);
    assert!(drawn(
        &w.rt,
        alfonso_core::panes::details_dialog::folders::FAILED
    ));
}

#[test]
fn add_folder_on_a_paired_holder_opens_its_picker_never_this_computers() {
    let (mut w, workshop) = folders_on_workshop(DETAILS_OFFERS, |_| {}, |_, _| {});
    w.until("Remove on the second folder", verified);
    assert_eq!(button(&w.rt, "Add folder…"), Some(true));
    press_enter_on(&mut w, "details-folder-add-there");
    // This computer's folder picker never opens, and nothing passes the
    // gate: opening the picker only reads the workshop's folders.
    assert!(w.rt.file_dialog().is_none());
    let which = window(&w, None);
    w.until("the workshop's folder picker", |rt| {
        details::picker_in(&rt.state, which).is_some()
    });
    w.until("the first page asked of the workshop", |_| {
        !asked_of(&workshop, CoreFolderBrowse).is_empty()
    });
    // A system picker's answer that comes for this page anyway picks
    // nothing.
    w.rt.update(move |s, tx| {
        details::pick_in(s, which, std::path::PathBuf::from("/holder/third"), tx);
    });
    w.idle();
    assert!(!drawn(&w.rt, "Add a folder to Atlas"));
    assert!(crate::gate::take_attempted().is_empty());
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(writes(&workshop, ProjectAddRoot), 0);
}

mod browse;

/// Inside the second folder: where the start moves to.
const IN_SECOND: &str = "/holder/second/src";

/// The workshop's details of the Alfonso, read again: it now starts at
/// `path`, on the same binding.
fn starts_at(w: &mut Paired, path: &'static str) {
    let agent = w.agent.clone();
    w.rt.update(move |s, _| {
        let (read, _) =
            alfonso_core::wire::details::details(&details_reply(PROJECT, Some(path))).unwrap();
        s.data.details.by_agent.insert(agent, read);
    });
}

/// The number of the resolution request the dialog holds now.
fn resolve_request(w: &Paired) -> u64 {
    details::resolve_request(&w.rt.state, window(w, None)).expect("a resolution asked")
}

/// The answer to the resolution request numbered `request` arrives now, as
/// the dialog's typed answer: what `reply` reads as, or a failure. The
/// dialog takes it before the test goes on.
fn late_answer(w: &mut Paired, request: u64, reply: Option<&[u8]>) {
    let drawn_on = review(w, window(w, None));
    let result = reply.map_or(Err(()), |bytes| projects::resolution(bytes).map_err(|_| ()));
    w.rt.update(move |s, _| {
        let answer = Answer::Resolved(request, result);
        s.data
            .agent_dialogs
            .replies
            .push(Reply::Details(Box::new(source::Reply {
                opening: drawn_on.opening,
                phase: drawn_on.phase,
                answer,
            })));
    });
    w.until("the answer taken", |rt| {
        rt.state.data.agent_dialogs.replies.is_empty()
    });
    w.idle();
}

/// Remove on `root`, pressed on the dialog as it shows now; nothing is
/// authorized or sent.
fn press_sends_nothing(w: &mut Paired, workshop: &Recorder, root: &'static str) {
    let drawn_on = review(w, window(w, None));
    w.rt.update(move |s, tx| details::press_remove(s, tx, root, &drawn_on));
    w.idle();
    assert!(crate::gate::take_authorized().is_empty(), "{root}");
    assert_eq!(writes(workshop, ProjectRemoveRoot), 0, "{root}");
}

#[test]
fn an_answer_to_an_earlier_resolution_never_lets_the_new_start_be_removed() {
    let (mut w, workshop) = folders_on_workshop(
        DETAILS_OFFERS,
        |workshop| {
            workshop.reply_when(
                ProjectResolve.name(),
                json!({"canonicalRoot": IN_SECOND}),
                walked(IN_SECOND, SECOND),
            );
        },
        |_, _| {},
    );
    w.until("Remove on the second folder", verified);
    let first = resolve_request(&w);
    let to_first = walked(STARTS_AT, FIRST);
    let to_second = walked(IN_SECOND, SECOND);

    // The start moves inside the second folder on the same binding, and
    // its resolution is held on the way.
    workshop.hold();
    starts_at(&mut w, IN_SECOND);
    w.until("the new start asked of the workshop", |_| {
        asked_of(&workshop, ProjectResolve).len() == 2
    });
    let second = resolve_request(&w);
    assert_ne!(first, second);
    // The earlier request's answer arrives first, as a success and as a
    // failure: neither lands, and the second folder can't be removed.
    late_answer(&mut w, first, Some(&to_first));
    late_answer(&mut w, first, None);
    assert!(nothing_removable(&w.rt));
    assert!(!drawn(&w.rt, "Couldn’t check where it starts."));
    press_sends_nothing(&mut w, &workshop, SECOND);

    // The current answer lands: the second folder is the start now, and
    // the first may go. The earlier answer arriving after it changes
    // nothing.
    workshop.answer();
    w.until("Remove on the first folder", |rt| {
        remove_button(rt, FIRST) == Some(true)
    });
    assert_eq!(remove_button(&w.rt, SECOND), None);
    late_answer(&mut w, first, Some(&to_first));
    assert_eq!(remove_button(&w.rt, SECOND), None);
    assert_eq!(remove_button(&w.rt, FIRST), Some(true));
    press_sends_nothing(&mut w, &workshop, SECOND);

    // Back to the first start: a fresh request, which neither earlier
    // answer completes, not even the one to the same question.
    workshop.hold();
    starts_at(&mut w, STARTS_AT);
    w.until("the first start asked again", |_| {
        asked_of(&workshop, ProjectResolve).len() == 3
    });
    let third = resolve_request(&w);
    assert!(third != first && third != second);
    late_answer(&mut w, first, Some(&to_first));
    late_answer(&mut w, second, Some(&to_second));
    assert!(nothing_removable(&w.rt));
    workshop.answer();
    w.until("Remove on the second folder again", verified);
    assert_eq!(remove_button(&w.rt, FIRST), None);
    assert_eq!(writes(&workshop, ProjectRemoveRoot), 0);
    // Each path went to the workshop exactly as the details gave it.
    assert_eq!(
        asked_of(&workshop, ProjectResolve),
        [
            json!({"canonicalRoot": STARTS_AT}),
            json!({"canonicalRoot": IN_SECOND}),
            json!({"canonicalRoot": STARTS_AT}),
        ]
    );
}
