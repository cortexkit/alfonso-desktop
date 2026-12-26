//! The review of a project's personal settings: each change named by the
//! member's own title, under the settings above the map that holds it,
//! never under the map or the project's id.

use serde_json::{Value, json};

use super::test_plans::{Synthetic, row};
use super::*;
use crate::panes::settings::levels::{Half, Reads, test_data};
use crate::wire::projects::Listing;
use crate::wire::settings::{EditAction, decode_schema};

const MODULE: &str = "demo";
const PROJECT: &str = "pj-0123456789abcdef";
const OTHER: &str = "pj-fedcba9876543210";
const DIGEST: &str = "sha256:personal";
const MAINTENANCE: &str = "/dreamer/project_settings/pj-0123456789abcdef/maintenance";
const BRANCHES: &str = "/dreamer/project_settings/pj-0123456789abcdef/branches";
const WINDOW: &str = "/dreamer/project_settings/pj-0123456789abcdef/window";
const NESTED: &str = "/profiles/work/projects/pj-0123456789abcdef/branches";
const HERE: Owner = Owner(1);

/// A setting saved only in the person's own file, changed live.
fn user_only(mut declaration: Value) -> Value {
    declaration["x-ck-layers"] = json!(["user"]);
    declaration["x-ck-apply"] = json!("live");
    declaration
}

/// A map keyed by project id that qualifies, whose entries hold a choice
/// and a list, both titled, and a number with no title.
fn per_project() -> Value {
    let entry = user_only(
        json!({"type":"object", "additionalProperties":false, "properties":{
            "maintenance":user_only(json!({"type":"string", "default":"follow",
                "title":"Nightly maintenance",
                "oneOf":[
                    {"const":"follow", "title":"Follow the stack setting"},
                    {"const":"on", "title":"On"},
                    {"const":"off", "title":"Off"}
                ]})),
            "branches":user_only(json!({"type":"array", "default":[],
                "title":"Other live branches", "items":user_only(json!({"type":"string"}))})),
            "window":user_only(json!({"type":"integer", "default":3}))
        }}),
    );
    user_only(json!({"type":"object", "x-ck-key-kind":"project_ref",
        "additionalProperties":false, "default":{}, "title":"Project settings",
        "patternProperties":{"^pj-[0-9a-f]{16}$": entry}}))
}

/// Background maintenance with its map of each project's settings, and an
/// ordinary map of profiles whose entries each hold such a map.
fn schema() -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": MODULE, "schema_digest": "personal",
            "schema": {"type":"object", "properties":{
                "dreamer":user_only(json!({"type":"object", "title":"Background maintenance",
                    "properties":{"project_settings":per_project()}})),
                "profiles":user_only(json!({"type":"object", "title":"Profiles",
                    "additionalProperties":user_only(json!({"type":"object",
                        "properties":{"projects":per_project()}}))}))
            }}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// The personal draft of the project at its first read: the person's own
/// file holds `saved`, whose members `sources` names.
fn personal(saved: Value, sources: Value) -> (SettingsState, Reads, DraftKey) {
    let key = DraftKey::personal_project(MODULE, PROJECT);
    let mut state = SettingsState::default();
    state.schemas.insert(MODULE.into(), Ok(schema()));
    let listing: Listing = serde_json::from_value(json!({
        "workspaces":[{"workspaceId":"W", "name":"Studio"}],
        "projects":[{"projectId":PROJECT, "name":"Atlas Web", "workspaceId":"W"},
            {"projectId":OTHER, "name":"Another Project", "workspaceId":"W"}]
    }))
    .unwrap();
    let projects = listing.projects.as_deref().unwrap();
    let mut reads = Reads::default();
    reads.listed(projects, 1);
    reads.personal_registry(Some(&listing));
    reads.personal_watch(true);
    let read = reads.begin(key.clone(), None, projects, 1).unwrap();
    let mut shown = test_data::show(&read, Half::Shown, 1, saved.clone(), sources);
    test_data::layer(&mut shown, "user", None, None, saved);
    let above = test_data::show(&read, Half::Above, 1, json!({}), json!({}));
    assert!(reads.receive(&mut state, &read, Half::Shown, Some(shown)));
    assert!(reads.receive(&mut state, &read, Half::Above, Some(above)));
    (state, reads, key)
}

/// While the watch opens again and the projects are listed again, a project's
/// own rows are drawn as before and nothing may be changed. They go once a
/// listing no longer names the project.
#[test]
fn a_project_s_own_rows_stay_drawn_while_its_proof_is_read_again() {
    let listing = |projects: Value| -> Listing {
        serde_json::from_value(json!({
            "workspaces":[{"workspaceId":"W", "name":"Studio"}], "projects": projects
        }))
        .unwrap()
    };
    let (state, mut reads, key) = personal(json!({}), json!({}));
    let label = reads.personal_drawn(&state, &key).map(str::to_owned);
    assert_eq!(label.as_deref(), Some("Studio / Atlas Web"));
    let same = listing(json!([
        {"projectId":PROJECT, "name":"Atlas Web", "workspaceId":"W"}
    ]));
    let steps: [fn(&mut Reads, &Listing); 3] = [
        |reads, _| {
            reads.personal_watch(false);
        },
        |reads, _| {
            reads.personal_registry(None);
        },
        |reads, same| {
            reads.personal_registry(Some(same));
        },
    ];
    for step in steps {
        step(&mut reads, &same);
        assert_eq!(reads.personal_drawn(&state, &key), label.as_deref());
        assert_eq!(reads.personal_proof(&state, &key), None);
    }
    reads.personal_watch(true);
    assert!(reads.personal_proof(&state, &key).is_some());

    reads.personal_registry(Some(&listing(json!([
        {"projectId":OTHER, "name":"Another Project", "workspaceId":"W"}
    ]))));
    assert_eq!(reads.personal_drawn(&state, &key), None);
    // Nothing was proven yet, so there is nothing to keep.
    assert_eq!(Reads::default().personal_drawn(&state, &key), None);
}

/// A member's Set, reviewed: the plan comes back, passes the check and
/// shows with the member's title and no parent for the map or the entry.
#[test]
fn a_reviewed_personal_set_is_named_by_the_member_s_title_alone() {
    let saved = json!({"dreamer":{"project_settings":{PROJECT:{"maintenance":"on"}}}});
    let (mut state, reads, key) = personal(saved, json!({(MAINTENANCE):"user"}));
    let proof = reads.personal_proof(&state, &key).unwrap();
    assert!(
        reads
            .edit_personal(&mut state, &proof, |forms| {
                forms.stage(MAINTENANCE, EditAction::Set(json!("off")))
            })
            .unwrap()
    );
    let mut review = LevelReview::default();
    let id = review.begin(&state, &reads, &key, HERE).unwrap().id;
    let plan = Synthetic::for_key(&key)
        .fields(json!([row(
            MODULE,
            None,
            MAINTENANCE,
            (Some(json!("on")), "user"),
            (Some(json!("off")), "user")
        )]))
        .plan(DIGEST);
    review.receive_plan(&state, &reads, &id, PlanAnswer::Plan(plan));
    let card = review
        .card(&state, &reads, &key, HERE)
        .expect("the plan is admitted and shown");
    assert!(card.approve.is_some());
    let [change] = card.changes.as_slice() else {
        panic!("one change")
    };
    assert_eq!(change.label, "Nightly maintenance");
    assert!(change.trail.is_empty(), "{:?}", change.trail);
    assert_eq!(change.saved.lines, ["On"]);
    assert_eq!(change.draft.lines, ["Off"]);
}

fn planned_personal() -> (SettingsState, Reads, DraftKey) {
    let saved = json!({"dreamer":{"project_settings":{PROJECT:{"maintenance":"on"}}}});
    let (mut state, reads, key) = personal(saved, json!({(MAINTENANCE):"user"}));
    let proof = reads.personal_proof(&state, &key).unwrap();
    assert_eq!(
        reads.edit_personal(&mut state, &proof, |forms| {
            forms.stage(MAINTENANCE, EditAction::Set(json!("off")))
        }),
        Some(true)
    );
    (state, reads, key)
}

fn maintenance_plan(key: &DraftKey) -> Synthetic {
    Synthetic::for_key(key).fields(json!([row(
        MODULE,
        None,
        MAINTENANCE,
        (Some(json!("on")), "user"),
        (Some(json!("off")), "user")
    )]))
}

#[test]
fn a_personal_plan_can_report_impact_on_another_registered_project() {
    let (state, reads, key) = planned_personal();
    let mut review = LevelReview::default();
    let id = review.begin(&state, &reads, &key, HERE).unwrap().id;
    let plan = maintenance_plan(&key)
        .set("/affected_projects", json!([OTHER]))
        .plan(DIGEST);
    review.receive_plan(&state, &reads, &id, PlanAnswer::Plan(plan));
    assert!(
        review
            .card(&state, &reads, &key, HERE)
            .unwrap()
            .approve
            .is_some()
    );
}

#[test]
fn a_personal_plan_with_the_wrong_edit_or_target_is_not_admitted() {
    let (state, reads, key) = planned_personal();
    let held = state.drafts[&key].held();
    let evidence = Evidence::of(&state, &reads, &key, held).unwrap();
    let admit = |edits: &[crate::wire::settings::Edit], plan: PlanView| {
        admission::admit(
            &admission::Request {
                key: &key,
                generation: 1,
                edits,
                media: None,
                evidence: &evidence,
            },
            &plan,
            &state,
            &reads,
        )
    };
    assert_eq!(
        admit(held, maintenance_plan(&key).plan(DIGEST)),
        Verdict::Admitted
    );
    let wrong_path = MAINTENANCE.replace(PROJECT, OTHER);
    assert_eq!(
        admit(
            held,
            maintenance_plan(&key)
                .set("/fields/0/path", json!(wrong_path))
                .plan(DIGEST)
        ),
        Verdict::Mismatch
    );
    let mut forged = held.to_vec();
    forged[0].project_id = Some(PROJECT.into());
    assert_eq!(
        admit(&forged, maintenance_plan(&key).plan(DIGEST)),
        Verdict::Mismatch
    );
    forged[0].project_id = None;
    forged[0].workspace_id = Some("W".into());
    assert_eq!(
        admit(&forged, maintenance_plan(&key).plan(DIGEST)),
        Verdict::Mismatch
    );
    forged[0].workspace_id = None;
    forged[0].layer = "project".into();
    assert_eq!(
        admit(&forged, maintenance_plan(&key).plan(DIGEST)),
        Verdict::Mismatch
    );
    let scoped = DraftKey::new(
        MODULE,
        crate::wire::settings::Level::Project(PROJECT.into()),
    );
    assert_eq!(
        admit(held, maintenance_plan(&scoped).plan(DIGEST)),
        Verdict::Mismatch
    );
}

/// Stale binding: the edit as it was staged, at the project's own member of
/// the person's file. `forge` changes the edit the draft holds after that:
/// before Review nothing is asked for, and once a review of the edit as it
/// was staged is open, or its plan is still being made, that plan can no
/// longer be approved. The draft keeps the edit as it stands.
#[track_caller]
fn a_forged_edit_is_never_reviewed_or_applied(forge: impl Fn(&mut crate::wire::settings::Edit)) {
    let forged = |state: &mut SettingsState, key: &DraftKey| {
        let before = state.drafts[key].held().to_vec();
        forge(&mut state.drafts.get_mut(key).unwrap().held_mut()[0]);
        assert_ne!(state.drafts[key].held(), before);
        state.drafts.clone()
    };
    let answer = |key: &DraftKey| PlanAnswer::Plan(maintenance_plan(key).plan(DIGEST));

    let (mut state, reads, key) = planned_personal();
    let held = forged(&mut state, &key);
    let mut review = LevelReview::default();
    assert_eq!(
        review.begin(&state, &reads, &key, HERE).err(),
        Some(Waiting::NoEdits)
    );
    assert_eq!(review.set_aside(&key), Some(words::PLAN_MISMATCH));
    assert!(review.unsent().is_none());
    assert_eq!(state.drafts, held);

    let (mut state, reads, key) = planned_personal();
    let mut review = LevelReview::default();
    let id = review.begin(&state, &reads, &key, HERE).unwrap().id;
    review.receive_plan(&state, &reads, &id, answer(&key));
    let approve = review
        .card(&state, &reads, &key, HERE)
        .and_then(|card| card.approve)
        .expect("the plan of the edit as staged can be approved");
    let held = forged(&mut state, &key);
    assert!(review.card(&state, &reads, &key, HERE).is_none());
    assert!(
        review
            .apply_sent(&state, &reads, &id, &approve.operation)
            .is_none()
    );
    assert!(!review.locked(&key));
    assert_eq!(state.drafts, held);

    let (mut state, reads, key) = planned_personal();
    let mut review = LevelReview::default();
    let id = review.begin(&state, &reads, &key, HERE).unwrap().id;
    let held = forged(&mut state, &key);
    review.receive_plan(&state, &reads, &id, answer(&key));
    assert!(review.card(&state, &reads, &key, HERE).is_none());
    assert!(review.unsent().is_none());
    assert_eq!(
        review.take_discards(),
        BTreeMap::from([(DIGEST.to_owned(), HERE)]),
        "the plan is given back unused"
    );
    assert_eq!(state.drafts, held);
}

#[test]
fn a_held_edit_forged_with_its_own_project_as_a_route_is_never_applied() {
    a_forged_edit_is_never_reviewed_or_applied(|edit| edit.project_id = Some(PROJECT.into()));
}

#[test]
fn a_held_edit_forged_with_another_project_as_a_route_is_never_applied() {
    a_forged_edit_is_never_reviewed_or_applied(|edit| edit.project_id = Some(OTHER.into()));
}

#[test]
fn a_held_edit_forged_with_a_workspace_as_a_route_is_never_applied() {
    a_forged_edit_is_never_reviewed_or_applied(|edit| edit.workspace_id = Some("W".into()));
}

#[test]
fn a_held_edit_forged_at_another_projects_member_is_never_applied() {
    a_forged_edit_is_never_reviewed_or_applied(|edit| {
        edit.path = MAINTENANCE.replace(PROJECT, OTHER);
    });
}

#[test]
fn a_held_edit_forged_to_write_the_projects_file_is_never_applied() {
    a_forged_edit_is_never_reviewed_or_applied(|edit| edit.layer = "project".into());
}

/// The person's file read again for `key` at `generation`, holding `entry`
/// as the project's own settings.
fn read_again(
    state: &mut SettingsState,
    reads: &mut Reads,
    key: &DraftKey,
    generation: u64,
    entry: Value,
) {
    let sources: serde_json::Map<String, Value> = entry
        .as_object()
        .unwrap()
        .keys()
        .map(|member| {
            let path = format!("/dreamer/project_settings/{PROJECT}/{member}");
            (path, json!("user"))
        })
        .collect();
    let file = json!({"dreamer":{"project_settings":{PROJECT:entry}}});
    let read = reads.begin(key.clone(), None, &[], 1).unwrap();
    let mut shown = test_data::show(
        &read,
        Half::Shown,
        generation,
        file.clone(),
        Value::Object(sources),
    );
    test_data::layer(&mut shown, "user", None, None, file);
    let above = test_data::show(&read, Half::Above, generation, json!({}), json!({}));
    assert!(reads.receive(state, &read, Half::Shown, Some(shown)));
    assert!(reads.receive(state, &read, Half::Above, Some(above)));
}

/// The same setting of the same project is saved elsewhere while its draft
/// is held: the next review is asked for over the file read since, shows the
/// value saved now beside the draft, and takes no plan that still starts
/// from the value the draft was made over. Reading again plans nothing.
#[test]
fn a_review_after_a_newer_save_starts_from_the_value_saved_now() {
    let (mut state, mut reads, key) = planned_personal();
    let held = state.drafts[&key].held().to_vec();
    read_again(
        &mut state,
        &mut reads,
        &key,
        2,
        json!({"maintenance":"follow"}),
    );
    let mut review = LevelReview::default();
    assert!(!review.after_read(&mut state, &reads, &key));
    assert!(review.unsent().is_none());
    assert_eq!(state.drafts[&key].base_generation(), 1);

    assert!(review.adopt_read(&mut state, &reads, &key, HERE));
    assert_eq!(state.drafts[&key].held(), held);
    let request = review.begin(&state, &reads, &key, HERE).unwrap();
    assert_eq!(request.bases, BTreeMap::from([(MODULE.to_owned(), 2)]));
    review.receive_plan(
        &state,
        &reads,
        &request.id,
        PlanAnswer::Plan(maintenance_plan(&key).plan(DIGEST)),
    );
    assert!(review.card(&state, &reads, &key, HERE).is_none());
    assert_eq!(review.set_aside(&key), Some(words::PLAN_MISMATCH));

    assert!(!review.adopt_read(&mut state, &reads, &key, HERE));
    let request = review.begin(&state, &reads, &key, HERE).unwrap();
    let now = Synthetic::for_key(&key).fields(json!([row(
        MODULE,
        None,
        MAINTENANCE,
        (Some(json!("follow")), "user"),
        (Some(json!("off")), "user")
    )]));
    review.receive_plan(
        &state,
        &reads,
        &request.id,
        PlanAnswer::Plan(now.plan(DIGEST)),
    );
    let card = review.card(&state, &reads, &key, HERE).unwrap();
    assert!(card.approve.is_some());
    assert_eq!(card.changes[0].saved.lines, ["Follow the stack setting"]);
    assert_eq!(card.changes[0].draft.lines, ["Off"]);
}

/// Of two edits, the one the newer file already holds is dropped when the
/// review begins and the other is planned alone; a draft with no other edit
/// ends there. A Reset of a member the newer file no longer has is such an
/// edit too.
#[test]
fn an_edit_the_newer_file_already_holds_is_dropped_at_review() {
    let (mut state, mut reads, key) = planned_personal();
    let proof = reads.personal_proof(&state, &key).unwrap();
    let branches = EditAction::Set(json!(["stable"]));
    assert_eq!(
        reads.edit_personal(&mut state, &proof, |forms| {
            forms.stage(BRANCHES, branches.clone())
        }),
        Some(true)
    );
    read_again(
        &mut state,
        &mut reads,
        &key,
        2,
        json!({"maintenance":"off"}),
    );
    assert_eq!(state.drafts[&key].held().len(), 2, "reading drops nothing");
    let mut review = LevelReview::default();
    assert!(review.adopt_read(&mut state, &reads, &key, HERE));
    let left = [key.edit(BRANCHES.into(), branches)];
    assert_eq!(state.drafts[&key].held(), left);
    let request = review.begin(&state, &reads, &key, HERE).unwrap();
    assert_eq!(request.edits, [left[0].config_edit()]);

    for (action, newer) in [
        (EditAction::Set(json!("off")), json!({"maintenance":"off"})),
        (EditAction::Remove, json!({})),
    ] {
        let (mut state, mut reads, key) = planned_personal();
        let proof = reads.personal_proof(&state, &key).unwrap();
        assert_eq!(
            reads.edit_personal(&mut state, &proof, |forms| {
                forms.stage(MAINTENANCE, action.clone())
            }),
            Some(true)
        );
        read_again(&mut state, &mut reads, &key, 2, newer);
        let mut review = LevelReview::default();
        let round = review.round(&key);
        assert!(review.adopt_read(&mut state, &reads, &key, HERE));
        assert!(!state.drafts.contains_key(&key), "{action:?}");
        assert_ne!(review.round(&key), round, "its controls act no more");
        assert_eq!(
            review.begin(&state, &reads, &key, HERE).err(),
            Some(Waiting::NoEdits)
        );
    }
}

/// After the daemon refuses a review because the file changed, a press drawn
/// before the file has been read again does nothing, even when that read is
/// at the same generation and holds the same values. The draft then waits
/// for nothing more than a new press.
#[test]
fn a_press_from_before_the_required_read_is_spent_even_at_the_same_generation() {
    use crate::panes::settings::Page;
    use crate::wire::settings::Level;

    let (mut state, mut reads, key) = planned_personal();
    let held = state.drafts.clone();
    let mut review = LevelReview::default();
    let id = review.begin(&state, &reads, &key, HERE).unwrap().id;
    assert!(
        review
            .receive_plan(&state, &reads, &id, PlanAnswer::BaseChanged)
            .is_some()
    );
    let page = PageDisplay {
        owner: HERE,
        visit: 0,
        page: Page::Module(MODULE.into()),
        level: Level::Project(PROJECT.into()),
    };
    let press = review.page_press(&state, &reads, &page, &key).unwrap();
    assert!(!review.adopt_read(&mut state, &reads, &key, HERE));
    assert_eq!(
        review.begin(&state, &reads, &key, HERE).err(),
        Some(Waiting::BaseChanged)
    );
    read_again(&mut state, &mut reads, &key, 1, json!({"maintenance":"on"}));
    assert!(review.after_read(&mut state, &reads, &key));
    assert!(!review.page_press_holds(&state, &reads, &page, &press));
    assert_eq!(review.set_aside(&key), Some(words::PLAN_BASE_CHANGED));
    assert_eq!(state.drafts, held);
    let press = review.page_press(&state, &reads, &page, &key).unwrap();
    assert!(review.page_press_holds(&state, &reads, &page, &press));
    assert_ne!(review.begin(&state, &reads, &key, HERE).unwrap().id, id);
}

/// The answer to a sent Apply is lost, and the file read after that holds one
/// of the draft's two edits. A draft whose project has gone since has no next
/// review to settle it, so that read takes the saved edit out and leaves the
/// other to discard; with nothing else left, the draft ends. One whose
/// project is still there keeps every edit until its next review. A read that
/// fails settles nothing for either.
#[test]
fn a_lost_apply_read_again_takes_saved_edits_out_of_a_stranded_draft_alone() {
    let branches = EditAction::Set(json!(["stable"]));
    let sent = || {
        let saved = json!({"dreamer":{"project_settings":{PROJECT:
            {"maintenance":"on", "branches":["old"]}}}});
        let sources = json!({(MAINTENANCE):"user", (BRANCHES):"user"});
        let (mut state, reads, key) = personal(saved, sources);
        let proof = reads.personal_proof(&state, &key).unwrap();
        let staged = reads.edit_personal(&mut state, &proof, |forms| {
            forms.stage(MAINTENANCE, EditAction::Set(json!("off")))
                && forms.stage(BRANCHES, branches.clone())
        });
        assert_eq!(staged, Some(true));
        let mut review = LevelReview::default();
        let plan = review.begin(&state, &reads, &key, HERE).unwrap().id;
        let answer = Synthetic::for_key(&key).fields(json!([
            row(
                MODULE,
                None,
                MAINTENANCE,
                (Some(json!("on")), "user"),
                (Some(json!("off")), "user")
            ),
            row(
                MODULE,
                None,
                BRANCHES,
                (Some(json!(["old"])), "user"),
                (Some(json!(["stable"])), "user")
            )
        ]));
        review.receive_plan(&state, &reads, &plan, PlanAnswer::Plan(answer.plan(DIGEST)));
        let card = review.card(&state, &reads, &key, HERE).unwrap();
        let operation = card.approve.unwrap().operation;
        let id = review
            .apply_sent(&state, &reads, &plan, &operation)
            .unwrap();
        assert!(
            review
                .receive_apply(&mut state, &reads, &id, ApplyAnswer::Lost)
                .is_some()
        );
        (state, reads, key, review)
    };
    let both = [
        ("off", json!(["old"]), true),
        ("off", json!(["stable"]), false),
    ];
    for stranded in [false, true] {
        for (maintenance, list, left) in &both {
            let (mut state, mut reads, key, mut review) = sent();
            let held = state.drafts[&key].held().to_vec();
            if stranded {
                let listing: Listing = serde_json::from_value(json!({
                    "workspaces":[{"workspaceId":"W", "name":"Studio"}],
                    "projects":[{"projectId":OTHER, "name":"Another Project",
                        "workspaceId":"W"}]
                }))
                .unwrap();
                reads.listed(listing.projects.as_deref().unwrap(), 2);
                reads.personal_registry(Some(&listing));
                assert!(reads.recheck_personal(&mut state));
            }
            let failed = reads.begin(key.clone(), None, &[], 1).unwrap();
            for half in [Half::Shown, Half::Above] {
                reads.receive(&mut state, &failed, half, None);
            }
            assert!(!review.after_read(&mut state, &reads, &key));
            assert!(review.locked(&key));
            assert_eq!(state.drafts[&key].held(), held);

            let entry = json!({"maintenance": maintenance, "branches": list});
            read_again(&mut state, &mut reads, &key, 2, entry);
            let round = review.round(&key);
            assert!(review.after_read(&mut state, &reads, &key));
            assert!(!review.locked(&key));
            if !stranded {
                assert_eq!(state.drafts[&key].held(), held);
            } else if *left {
                let rest = [key.edit(BRANCHES.into(), branches.clone())];
                assert_eq!(state.drafts[&key].held(), rest);
                assert!(state.drafts[&key].personal_stranded());
            } else {
                assert!(!state.drafts.contains_key(&key));
                assert_ne!(review.round(&key), round, "its controls act no more");
            }
        }
    }
}

/// The card of a plan with `rows` for the project's personal draft.
fn card(rows: Value) -> Card {
    let key = DraftKey::personal_project(MODULE, PROJECT);
    let plan = Synthetic::for_key(&key).fields(rows).plan(DIGEST);
    let mut state = SettingsState::default();
    state.schemas.insert(MODULE.into(), Ok(schema()));
    plan_card(
        &state,
        &plan,
        CardContext {
            plan: &PlanId {
                key,
                owner: HERE,
                serial: 1,
            },
            module: MODULE,
            edits: 3,
            sent: false,
            failure: None,
        },
    )
}

/// A member's Reset, a member with no title and a member of a map inside
/// an ordinary map's entry: each is named by the member, with the settings
/// above the map, and the ordinary map's entry by its own key, as parents.
#[test]
fn a_reviewed_personal_reset_keeps_only_the_settings_above_the_map() {
    let card = card(json!([
        row(
            MODULE,
            None,
            BRANCHES,
            (Some(json!(["stable"])), "user"),
            (Some(json!([])), "default")
        ),
        row(
            MODULE,
            None,
            WINDOW,
            (Some(json!(5)), "user"),
            (Some(json!(3)), "default")
        ),
        row(
            MODULE,
            None,
            NESTED,
            (Some(json!(["main"])), "user"),
            (None, "default")
        ),
    ]));
    let shown: Vec<(&str, &[String])> = card
        .changes
        .iter()
        .map(|change| (change.label.as_str(), change.trail.as_slice()))
        .collect();
    let above = ["Profiles".to_owned(), "work".to_owned()];
    assert_eq!(
        shown,
        [
            ("Other live branches", &[] as &[String]),
            ("window", &[] as &[String]),
            ("Other live branches", &above as &[String]),
        ]
    );
}

/// The names the review gives changes inside the map: never the project's
/// id, and never the map but for the map itself or a whole entry.
#[test]
fn change_labels_inside_a_map_keyed_by_project_ids() {
    let schema = schema();
    for (path, label) in [
        (MAINTENANCE, "Nightly maintenance"),
        (WINDOW, "window"),
        (
            "/dreamer/project_settings/pj-0123456789abcdef/branches/0",
            "Other live branches \u{b7} item 1",
        ),
        (NESTED, "Other live branches"),
        ("/dreamer/project_settings", "Project settings"),
        (
            "/dreamer/project_settings/pj-0123456789abcdef",
            "Project settings",
        ),
        ("/profiles/work", "Profiles \u{b7} work"),
    ] {
        assert_eq!(
            change_label(&schema, path).as_deref(),
            Some(label),
            "{path}"
        );
        assert_eq!(shown::label(Some(&schema), path), label, "{path}");
    }
}
