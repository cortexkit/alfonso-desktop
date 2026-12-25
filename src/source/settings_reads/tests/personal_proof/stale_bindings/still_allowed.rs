//! What leaves the person's own settings for one project open to a press.
//! Each test makes a change near the page that says nothing against the
//! project: a failure that has passed, a watch that doesn't list it, the
//! same listing again, a new name, or something another project, window or
//! scope holds. A new press on the page as it then stands acts, once, on
//! that project's own draft alone, and what the change has no bearing on (a
//! press already drawn, an open edit, an open review) still counts.

use super::held_drafts::{
    Loss, add, assert_plans_only_the_unrelated_edit, claim, edit_project_file, everywhere,
    open_sheet, read_everywhere, showing_lists, unrelated, waiting,
};
use super::*;

const THERE: review::Owner = review::Owner(2);

/// The edit [`turn_on`] makes.
fn on(id: &str) -> Vec<alfonso_core::wire::settings::Edit> {
    vec![key(id).edit(path(id), EditAction::Set(json!(true)))]
}

/// The one request the driver was asked for: the approval of `id`'s draft.
#[track_caller]
fn sent_apply(driver: &mut Driver, id: &str) -> review::ApplyId {
    let requests = calls(driver);
    let [Request::LevelApply { id: sent, .. }] = requests.as_slice() else {
        panic!("one approval, not {requests:?}");
    };
    assert_eq!(*sent.key(), key(id));
    sent.clone()
}

/// On project `id`'s page as it stands now, a press of its control, then
/// Review and Apply, each act once and on that project's own draft alone:
/// one edit, one plan of exactly that edit and one approval. No other draft
/// changes, and the save ends this one.
#[track_caller]
fn a_new_press_acts_on_its_own_draft_alone(driver: &mut Driver, data: &mut Data, id: &'static str) {
    calls(driver);
    let mut held = edits(data);
    turn_on(data, id);
    held.insert(key(id), on(id));
    assert_eq!(edits(data), held);
    assert!(calls(driver).is_empty(), "an edit asks for nothing");
    let plan = review(driver, data, id);
    let operation = open_card(data, &plan, id);
    assert!(approve(driver, data, &plan, &operation));
    let sent = sent_apply(driver, id);
    assert_eq!(edits(data), held);
    take_level_apply(data, &sent, review::ApplyAnswer::Applied);
    held.remove(&key(id));
    assert_eq!(edits(data), held);
}

/// The registry, the watch or the connection fails for a time, with nothing
/// changed on the page and with a draft held. While it fails nothing acts;
/// after the next successful check a new press does.
#[test]
fn writes_come_back_after_a_failure_once_a_new_check_succeeds() {
    for loss in Loss::ALL {
        for drafted in [false, true] {
            let what = format!("{loss:?}, draft held: {drafted}");
            let (mut driver, mut data) = showing(A);
            if drafted {
                turn_on(&mut data, A);
            }
            let held = edits(&data);
            loss.begin(&mut data);
            let during = draw(&data, A);
            press_stale(&mut driver, &mut data, &during, &what);
            review_refused(&mut driver, &mut data, A);
            loss.end(&mut driver, &mut data, &both_off());
            assert_eq!(edits(&data), held, "{what}");
            a_new_press_acts_on_its_own_draft_alone(&mut driver, &mut data, A);
            assert_eq!(claim(&data, A), None, "{what}");
        }
    }
}

/// The settings watch lists a project only once it has settings of its own.
/// A live list with no row for project A, whether or not it has one for
/// another project, says nothing against it, even where the list before had
/// one: its draft stands and a new press acts. An open review waits only for
/// the settings such a list has read again, and can then be applied.
#[test]
fn a_live_watch_that_lists_no_row_for_the_project_leaves_its_settings_open() {
    let watch = |data: &mut Data, rows: &[(&str, &str)]| {
        take_watch(data, WatchEvent::Resync(snapshot(rows)));
    };
    for rows in [&[(B, "W")][..], &[]] {
        let (mut driver, mut data) = showing(A);
        watch(&mut data, &[(A, "W"), (B, "W")]);
        answer_reads(&mut driver, &mut data, A, 1, &both_off());
        let drawn = draw_review(&mut driver, &mut data, A);
        watch(&mut data, rows);
        assert!(proof(&data, A).is_some(), "{rows:?}");
        assert!(!data.settings.drafts[&key(A)].personal_stranded());
        let sent = polled(&mut driver, &mut data, A);
        assert!(sent.acts.is_empty(), "{rows:?}: {:?}", sent.acts);
        answer_all(&mut data, &sent, 1, &both_off());
        let sent = polled(&mut driver, &mut data, A);
        assert!(sent.given_back.is_empty(), "{rows:?}: the review stays");
        let (plan, operation) = drawn.apply.unwrap();
        assert_eq!(Driver::level_review(&data).unsent(), Some(&plan));
        assert!(approve(&mut driver, &mut data, &plan, &operation));
        let sent = sent_apply(&mut driver, A);
        take_level_apply(&mut data, &sent, review::ApplyAnswer::Applied);

        answer_reads(&mut driver, &mut data, A, 1, &both_off());
        a_new_press_acts_on_its_own_draft_alone(&mut driver, &mut data, A);
    }
}

/// Reads each project's page as a daemon does that serves the person's own
/// file, with both projects' entries in it, as part of every project's
/// settings.
fn read_projects(data: &mut Data) {
    for id in [A, B] {
        let read = levels::Reads::default()
            .begin(project_key(id), None, &[], 0)
            .unwrap();
        let [shown, above] = [Half::Shown, Half::Above].map(|half| {
            let mut show = answer_show(&read, half, 1);
            show.effective["maintenance"] = both_off()["maintenance"].clone();
            for project in [A, B] {
                show.sources.insert(path(project), "user".into());
            }
            show
        });
        Driver::sample_shows(data, &project_key(id), shown, above);
    }
}

/// The daemon's plan for project A's own edit as a daemon reports it that
/// says how the person's file reads in every project: the edit's row, the
/// same row as projects A and B read it, and both named as affected.
/// `change` is then made to its changeset.
fn plan_with_impact(change: impl FnOnce(&mut Value)) -> PlanView {
    plan_with(|changeset| {
        let edited = changeset["fields"][0].clone();
        let rows = [json!(null), json!(A), json!(B)].map(|project| {
            let mut row = edited.clone();
            row["project_id"] = project;
            row
        });
        changeset["fields"] = json!(rows);
        changeset["affected_projects"] = json!([A, B]);
        change(changeset);
    })
}

/// A plan says what the edit means for other projects as well. Naming
/// project B there makes it no other edit, so it is shown and applied, and
/// is asked for with project A's edit alone.
#[test]
fn a_plan_that_reports_its_effect_on_another_project_can_be_applied() {
    let (mut driver, mut data) = showing(A);
    read_projects(&mut data);
    turn_on(&mut data, A);
    let held = edits(&data);
    let plan = review(&mut driver, &mut data, A);
    let answer = review::PlanAnswer::Plan(plan_with_impact(|_| ()));
    take_level_plan(&mut data, &plan, answer);
    let operation = approval(&data, &key(A)).unwrap_or_else(|| {
        panic!(
            "the plan can be approved, not set aside: {:?}",
            Driver::level_review(&data).set_aside(&key(A))
        )
    });
    assert_eq!(operation.target, "sha256:answered");
    assert!(approve(&mut driver, &mut data, &plan, &operation));
    sent_apply(&mut driver, A);
    assert_eq!(edits(&data), held);
}

/// The rows and files a plan names beside the edit are still all checked: a
/// project the registry doesn't list, one named twice, a second setting, a
/// value project B doesn't have, and a file other than the person's own each
/// set the plan aside, and the draft keeps its edit.
#[test]
fn every_project_and_file_in_a_plan_with_other_effects_is_still_checked() {
    type Change = fn(&mut Value);
    let wrong: [(&str, Change, &str); 6] = [
        (
            "affects a project the registry doesn't list",
            |plan| plan["affected_projects"] = json!([A, B, NEWCOMER]),
            words::PLAN_UNVERIFIED,
        ),
        (
            "has a row for a project the registry doesn't list",
            |plan| plan["fields"][2]["project_id"] = json!(NEWCOMER),
            words::PLAN_UNVERIFIED,
        ),
        (
            "names an affected project twice",
            |plan| plan["affected_projects"] = json!([A, B, B]),
            words::PLAN_MISMATCH,
        ),
        (
            "changes project B's own setting too",
            |plan| {
                let mut row = plan["fields"][0].clone();
                row["path"] = json!(path(B));
                plan["fields"].as_array_mut().unwrap().push(row);
            },
            words::PLAN_MISMATCH,
        ),
        (
            "reports a value project B doesn't have",
            |plan| plan["fields"][2]["old"]["value"] = json!(true),
            words::PLAN_MISMATCH,
        ),
        (
            "writes project B's file too",
            |plan| {
                plan["apply_plan"]["project_file_approvals"] = json!([{"operation": "write",
                    "target": {"module": MODULE, "layer": "project", "project_id": B}}]);
            },
            words::PLAN_MISMATCH,
        ),
    ];
    for (what, change, notice) in wrong {
        let (mut driver, mut data) = showing(A);
        read_projects(&mut data);
        turn_on(&mut data, A);
        let held = edits(&data);
        let plan = review(&mut driver, &mut data, A);
        let answer = review::PlanAnswer::Plan(plan_with_impact(change));
        take_level_plan(&mut data, &plan, answer);
        assert!(approval(&data, &key(A)).is_none(), "a plan that {what}");
        assert_eq!(
            Driver::level_review(&data).set_aside(&key(A)),
            Some(notice),
            "a plan that {what}"
        );
        let sent = polled(&mut driver, &mut data, A);
        assert!(sent.acts.is_empty(), "{what}: {:?}", sent.acts);
        assert_eq!(sent.given_back, ["sha256:answered"], "{what}");
        assert_eq!(edits(&data), held, "{what}");
        a_new_press_acts_on_its_own_draft_alone(&mut driver, &mut data, A);
    }
}

/// The watch starts to list a project a plan names, after that plan was
/// asked for. The plan can't be checked against what was known then, so it
/// is set aside, while a plan that names no other project stays open.
/// Neither strands project A's draft.
#[test]
fn a_watch_that_starts_to_list_a_project_sets_aside_only_a_plan_naming_it() {
    for named in [true, false] {
        let (mut driver, mut data) = showing(A);
        read_projects(&mut data);
        turn_on(&mut data, A);
        let held = edits(&data);
        let plan = review(&mut driver, &mut data, A);
        let answer = if named {
            plan_with_impact(|_| ())
        } else {
            plan_with(|_| ())
        };
        take_level_plan(&mut data, &plan, review::PlanAnswer::Plan(answer));
        let operation = approval(&data, &key(A)).expect("the plan can be approved");
        take_watch(&mut data, WatchEvent::Resync(snapshot(&[(B, "W")])));
        assert_eq!(approval(&data, &key(A)).is_none(), named);
        assert_eq!(
            approve(&mut driver, &mut data, &plan, &operation),
            !named,
            "names project B: {named}"
        );
        assert_eq!(edits(&data), held);
        assert!(!data.settings.drafts[&key(A)].personal_stranded());
        if named {
            a_new_press_acts_on_its_own_draft_alone(&mut driver, &mut data, A);
        } else {
            sent_apply(&mut driver, A);
        }
    }
}

/// Project A's own file gives the same setting a value too, which the
/// project then uses. The page's control for the person's own file still
/// shows and changes what that file saves: Reset takes it out, a new value
/// is set there, and the project's file is never named.
#[test]
fn a_value_in_the_projects_own_file_leaves_the_persons_own_setting_open() {
    let (mut driver, mut data) = showing(A);
    let read = levels::Reads::default()
        .begin(project_key(A), None, &[], 0)
        .unwrap();
    let above = answer_show(&read, Half::Above, 1);
    let mut shown = answer_show(&read, Half::Shown, 1);
    let file = saved(&[(A, true)]);
    shown.effective["maintenance"] = file["maintenance"].clone();
    shown.sources.insert(path(A), "project".into());
    shown.layers.push(alfonso_core::wire::settings::Layer {
        layer: "project".into(),
        workspace_id: None,
        project_id: Some(A.into()),
        document: file,
    });
    Driver::sample_shows(&mut data, &project_key(A), shown, above);
    let reads = Driver::level_reads(&data);
    let at = path(A);
    let read_as = |of: &DraftKey| {
        let show = reads.shown(&data.settings, of).expect("it is read");
        (show.value_at(&at).cloned(), show.source_of(&at))
    };
    assert_eq!(
        read_as(&project_key(A)),
        (Some(json!(true)), Some("project"))
    );
    assert_eq!(read_as(&key(A)), (Some(json!(false)), Some("user")));

    let now = draw(&data, A);
    assert_eq!(
        page_edit(&mut data, &now.display, &now.control, |forms| {
            forms.stage(&path(A), EditAction::Remove)
        }),
        Some(true)
    );
    let reset = vec![key(A).edit(path(A), EditAction::Remove)];
    assert_eq!(edits(&data), BTreeMap::from([(key(A), reset)]));
    let press = discard_press(&data, &key(A));
    assert!(discard(&mut data, &press));
    a_new_press_acts_on_its_own_draft_alone(&mut driver, &mut data, A);
}

/// Two windows show project A's page. Each window's new press changes the
/// one draft they share, and the window that reviews it is the one that can
/// apply it, once.
#[test]
fn two_windows_on_one_project_take_turns_on_one_draft() {
    let (mut driver, mut data) = showing(A);
    let press = |data: &mut Data, window, action: EditAction| {
        let page = display(window, A, false);
        let control = page_press(data, &page, &key(A));
        page_edit(data, &page, &control, |forms| forms.stage(&path(A), action))
    };
    let only = |action| BTreeMap::from([(key(A), vec![key(A).edit(path(A), action)])]);
    for (window, action) in [
        (HERE, EditAction::Set(json!(true))),
        (THERE, EditAction::Remove),
        (HERE, EditAction::Set(json!(true))),
    ] {
        assert_eq!(press(&mut data, window, action.clone()), Some(true));
        assert_eq!(edits(&data), only(action), "{window:?}");
    }

    driver.plan_level(None, &mut data, &key(A), THERE);
    let sent = Sent::of(calls(&mut driver));
    let [Request::LevelPlan { id: plan, .. }] = sent.acts.as_slice() else {
        panic!("one plan, not {:?}", sent.acts);
    };
    assert_eq!((&plan.key, plan.owner), (&key(A), THERE));
    let plan = plan.clone();
    take_level_plan(
        &mut data,
        &plan,
        review::PlanAnswer::Plan(plan_with(|_| ())),
    );
    assert!(approval(&data, &key(A)).is_none(), "not this window's");
    assert_eq!(waiting(&data, &key(A)), Some(review::Waiting::Elsewhere));
    let operation = Driver::level_review(&data)
        .card(&data.settings, Driver::level_reads(&data), &key(A), THERE)
        .and_then(|card| card.approve)
        .expect("the window that asked for the plan can approve it")
        .operation;
    assert!(approve(&mut driver, &mut data, &plan, &operation));
    assert!(!approve(&mut driver, &mut data, &plan, &operation));
    let sent = sent_apply(&mut driver, A);
    take_level_apply(&mut data, &sent, review::ApplyAnswer::Applied);
    assert!(data.settings.drafts.is_empty());
}

/// Everywhere's draft holds an edit of the same module, saved in the same
/// file, made before project A's or after. Neither waits for the other, and
/// each is reviewed on its own.
#[test]
fn an_everywhere_draft_leaves_the_projects_own_settings_open() {
    for first in [true, false] {
        let (mut driver, mut data) = showing(A);
        read_everywhere(&mut data);
        let edit_everywhere = |data: &mut Data| {
            let all = everywhere();
            let mut forms = data.settings.draft_forms(&all).expect("it can be edited");
            assert!(forms.stage("/idle_timeout", unrelated().action));
        };
        if first {
            edit_everywhere(&mut data);
            assert_eq!(claim(&data, A), None, "Everywhere's draft holds no page");
            turn_on(&mut data, A);
        } else {
            turn_on(&mut data, A);
            edit_everywhere(&mut data);
        }
        assert_eq!(claim(&data, A), Some(key(A)));
        let both = BTreeMap::from([(everywhere(), vec![unrelated()]), (key(A), on(A))]);
        assert_eq!(edits(&data), both);
        assert_plans_only_the_unrelated_edit(&mut driver, &mut data);
        assert_eq!(edits(&data), both);
        a_new_press_acts_on_its_own_draft_alone(&mut driver, &mut data, A);
        assert_eq!(
            edits(&data),
            BTreeMap::from([(everywhere(), vec![unrelated()])])
        );
    }
}

/// The watch places project B in another workspace than the registry does,
/// which strands B's draft. Once the settings that list has read again are
/// in, project A's control, drawn before all that, still edits, and A's open
/// review can still be applied.
#[test]
fn a_clash_about_another_project_leaves_a_drawn_press_and_an_open_review() {
    for reviewed in [false, true] {
        let (mut driver, mut data) = showing(A);
        turn_on(&mut data, B);
        let mut held = edits(&data);
        let drawn = if reviewed {
            draw_review(&mut driver, &mut data, A)
        } else {
            draw(&data, A)
        };
        take_watch(&mut data, WatchEvent::Resync(snapshot(&[(B, "X")])));
        assert!(data.settings.drafts[&key(B)].personal_stranded());
        assert!(proof(&data, A).is_some());
        let sent = polled(&mut driver, &mut data, A);
        assert!(sent.acts.is_empty(), "{:?}", sent.acts);
        assert!(sent.given_back.is_empty(), "{:?}", sent.given_back);
        answer_all(&mut data, &sent, 1, &both_off());
        if let Some((plan, operation)) = &drawn.apply {
            assert!(!data.settings.drafts[&key(A)].personal_stranded());
            assert!(approve(&mut driver, &mut data, plan, operation));
            let sent = sent_apply(&mut driver, A);
            take_level_apply(&mut data, &sent, review::ApplyAnswer::Applied);
        } else {
            assert_eq!(
                page_edit(&mut data, &drawn.display, &drawn.control, |forms| {
                    forms.stage(&path(A), EditAction::Set(json!(true)))
                }),
                Some(true)
            );
            held.insert(key(A), on(A));
        }
        assert_eq!(edits(&data), held);
        review_refused(&mut driver, &mut data, B);
    }
}

/// The registry is read again and answers just what it did before, with no
/// failure between. What was drawn or open before still counts, while that
/// read is under way and after it: a control of either file, an Add sheet, a
/// number half typed, and a review, which is not planned again.
#[test]
fn the_same_listing_read_again_ends_nothing_that_is_open() {
    let read_again = |driver: &mut Driver, data: &mut Data, during: &mut dyn FnMut(&mut Data)| {
        for answered in [false, true] {
            if answered {
                let serial = data.settings_reads.levels.registry.serial;
                answer_registry(driver, data);
                assert!(data.settings_reads.levels.registry.serial > serial);
            } else {
                data.settings_reads.levels.registry.due = true;
                assert_eq!(polled(driver, data, A).registry, 1);
            }
            during(data);
            let sent = polled(driver, data, A);
            assert!(sent.acts.is_empty(), "{:?}", sent.acts);
            assert!(sent.reads.is_empty(), "{:?}", sent.reads);
            assert!(sent.given_back.is_empty(), "{:?}", sent.given_back);
            assert_eq!(sent.registry, 0);
        }
    };

    // A control of the person's own file, and one of the project's file.
    let (mut driver, mut data) = showing(A);
    let drawn = draw(&data, A);
    let page = display(HERE, A, false);
    let file = page_press(&data, &page, &project_key(A));
    read_again(&mut driver, &mut data, &mut |data| {
        for press in [&drawn.control, &file] {
            assert!(Driver::level_review(data).page_stage_holds(
                &data.settings,
                Driver::level_reads(data),
                &page,
                press,
            ));
        }
    });
    assert_eq!(
        page_edit(&mut data, &page, &drawn.control, |forms| {
            forms.stage(&path(A), EditAction::Set(json!(true)))
        }),
        Some(true)
    );
    assert_eq!(edits(&data), BTreeMap::from([(key(A), on(A))]));

    // An Add sheet.
    let (mut driver, mut data) = showing_lists(A);
    let sheet = open_sheet(&mut data);
    read_again(&mut driver, &mut data, &mut |_| ());
    assert!(matches!(add(&mut data, &sheet), Some(Ok(_))));

    // A number half typed.
    let (mut driver, mut data) = showing(A);
    let start = page_press(&data, &page, &project_key(A));
    let type_in = |data: &mut Data, press: &review::PagePress, text: &str| {
        page_edit(data, &page, press, |forms| forms.type_value("/limit", text))
    };
    assert_eq!(type_in(&mut data, &start, "1x"), Some(true));
    let typing = page_press(&data, &page, &project_key(A));
    read_again(&mut driver, &mut data, &mut |data| {
        let draft = &data.settings.drafts[&project_key(A)];
        assert_eq!(draft.typed_text("/limit"), Some("1x"));
        assert_eq!(claim(data, A), Some(project_key(A)));
    });
    assert_eq!(type_in(&mut data, &typing, "12"), Some(true));
    let typed = project_key(A).edit("/limit".into(), EditAction::Set(json!(12)));
    assert_eq!(
        edits(&data),
        BTreeMap::from([(project_key(A), vec![typed])])
    );

    // An open review.
    let (mut driver, mut data) = showing(A);
    let (plan, operation) = draw_review(&mut driver, &mut data, A).apply.unwrap();
    read_again(&mut driver, &mut data, &mut |data| {
        assert_eq!(Driver::level_review(data).unsent(), Some(&plan));
        assert_eq!(approval(data, &key(A)).as_ref(), Some(&operation));
    });
    assert!(approve(&mut driver, &mut data, &plan, &operation));
    sent_apply(&mut driver, A);
}

/// The project, or its workspace, gets a new name, and its id and workspace
/// stay the same. The draft keeps its edit and the page, and is named as the
/// project is now.
#[test]
fn a_renamed_project_keeps_its_draft_under_its_current_name() {
    let mut workspace = both();
    workspace.workspaces.as_mut().unwrap()[0].name = "Atelier".into();
    let renamed = [
        (
            listing(&[(A, "Atlas Site", "W"), (B, "Atlas Web", "W")]),
            "Studio / Atlas Site",
        ),
        (workspace, "Atelier / Atlas Web"),
    ];
    for (listing, name) in renamed {
        let (mut driver, mut data) = showing(A);
        turn_on(&mut data, A);
        let held = edits(&data);
        take_registry(&mut data, Some(listing));
        let draft = &data.settings.drafts[&key(A)];
        assert_eq!(draft.personal_label(), Some(name));
        assert!(!draft.personal_stranded(), "{name}");
        assert_eq!(proof(&data, A).unwrap().label(), name);
        assert_eq!(edits(&data), held, "{name}");
        assert_eq!(claim(&data, A), Some(key(A)), "{name}");
        assert_eq!(edit_project_file(&mut data, A), None, "{name}");
        assert_eq!(edit_project_file(&mut data, B), Some(true), "{name}");
        a_new_press_acts_on_its_own_draft_alone(&mut driver, &mut data, A);
    }
}
