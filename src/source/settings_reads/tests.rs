use super::*;
use alfonso_core::panes::settings::words;
use alfonso_core::wire::Link;
use alfonso_core::wire::settings::{
    EditAction, PlanView, decode_modules, decode_plan, decode_schema,
};
use levels::{Half, ShowTarget};
use serde_json::{Value, json};

/// An apply with no proof that it stayed here may have been made, so the
/// review reads the settings again and doesn't offer it as refused.
#[test]
fn an_apply_that_may_have_arrived_is_lost_and_one_that_never_left_is_refused() {
    let answer = |error| apply_answer::<()>(Err(error));
    assert!(matches!(
        answer(CallError::NotSent("the answer couldn't be read".into())),
        review::ApplyAnswer::Lost
    ));
    assert!(matches!(
        answer(alfonso_core::wire::no_link()),
        review::ApplyAnswer::Refused(_)
    ));
}

fn stamp_sample(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("fixtures/config-stamp-v1")
        .join(format!("{name}.json"));
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn module_refusal(reply: &Value) -> CallError {
    CallError::Module(serde_json::from_value(reply.clone()).unwrap())
}

/// Replies recorded from the real stamp/unstamp handlers, played through
/// the functions that turn a typed call's result into settings-page text.
#[test]
fn config_stamp_plan_and_status_replies_read_as_settings_pages_expect() {
    for (name, fields) in [
        ("stamp", 5),
        ("plan-get-stamp", 5),
        ("unstamp", 1),
        ("plan-get-unstamp", 1),
        ("pending-proposal", 2),
    ] {
        let sample = stamp_sample(name);
        let view: ConfigPlanView = serde_json::from_value(sample["reply"]["view"].clone()).unwrap();
        match plan_answer(Ok(view)) {
            review::PlanAnswer::Plan(plan) => {
                assert_eq!(plan.fields.len(), fields, "{name}");
                assert_eq!(
                    plan.digest,
                    sample["reply"]["view"]["digest"].as_str().unwrap()
                );
            }
            _ => panic!("{name}: plan reply was not read as a plan"),
        }
    }
    let refused = stamp_sample("stamp-unreadable");
    match plan_answer(Err(module_refusal(&refused["reply"]))) {
        review::PlanAnswer::Refused(words) => {
            assert!(
                words.contains("configuration input must be a regular non-symlink file"),
                "{words}"
            );
        }
        _ => panic!("path_invalid refusal was not read as a refusal"),
    }

    for (name, state, pending) in [
        ("status-unstamped", "unstamped", 0),
        // The project's settings file waits in both.
        ("status-stamped", "stamped", 1),
        ("status-hand-edited", "stamped", 2),
        ("status-after-unstamp", "unstamped", 0),
    ] {
        let sample = stamp_sample(name);
        let status: subc_client_rs::ConfigStatus =
            serde_json::from_value(sample["reply"]["status"].clone()).unwrap();
        assert_eq!(status.state.as_str(), state, "{name}");
        assert_eq!(status.pending_proposals, pending, "{name}");
    }
}

#[test]
fn config_stamp_apply_replies_read_as_applied_or_why_nothing_applied() {
    for name in ["apply-stamp-approved", "apply-unstamp-approved"] {
        let sample = stamp_sample(name);
        let reply = &sample["reply"];
        assert_eq!(reply["op"], "config.apply");
        assert_eq!(reply["restart_required"], false);
        let response = subc_client_rs::ConfigApplyResponse {
            generation: reply["generation"].as_u64().unwrap(),
            restart_required: reply["restart_required"].as_bool().unwrap(),
        };
        assert!(
            matches!(apply_answer(Ok(response)), review::ApplyAnswer::Applied),
            "{name}"
        );
    }
    assert!(matches!(
        apply_answer::<()>(Err(module_refusal(&stamp_sample("apply-stale")["reply"]))),
        review::ApplyAnswer::SharedRecordChanged
    ));
    assert!(matches!(
        apply_answer::<()>(Err(module_refusal(
            &stamp_sample("apply-changed-since-review")["reply"]
        ))),
        review::ApplyAnswer::BaseChanged
    ));
    match apply_answer::<()>(Err(module_refusal(
        &stamp_sample("apply-declined")["reply"],
    ))) {
        review::ApplyAnswer::Declined(words) => {
            assert!(
                words.contains("approval was declined or unanswered"),
                "{words}"
            );
        }
        _ => panic!("approval_declined was not read as declined"),
    }
    match apply_answer::<()>(Err(module_refusal(
        &stamp_sample("apply-terminal")["reply"],
    ))) {
        review::ApplyAnswer::Refused(words) => assert_eq!(
            words,
            "There is no way to approve this change right now: neither this computer's prompt nor your phone can take it."
        ),
        _ => panic!("approval_surface_unavailable was not read as refused"),
    }
    match apply_answer::<()>(Err(module_refusal(
        &stamp_sample("apply-non-owner")["reply"],
    ))) {
        review::ApplyAnswer::Refused(words) => assert_eq!(
            words,
            "Only the user that CortexKit runs as can change its settings."
        ),
        _ => panic!("owner_required was not read as refused"),
    }
}

fn driver() -> (Driver, Data) {
    (
        Driver {
            calls: Some(Vec::new()),
            now: Some(Instant::now()),
            ..Driver::default()
        },
        Data::new(Link::Connected {
            modules: 1,
            ready: 1,
        }),
    )
}

/// The one window these tests show Settings in.
const HERE: review::Owner = review::Owner(1);

fn poll(
    driver: &mut Driver,
    data: &mut Data,
    key: Option<&DraftKey>,
    key_row: Option<&str>,
    looks_only: bool,
) -> Vec<Request> {
    driver.poll(
        None,
        data,
        Demand::of(vec![WindowDemand {
            window: HERE,
            shown: key.is_some(),
            key: key.cloned(),
            opened_from: Some("B".into()),
            key_row: key_row.map(str::to_owned),
            level_menu: false,
            looks_only,
            model_offers: None,
            model_names: Vec::new(),
            unnamed_projects: false,
            searched: Vec::new(),
            searching: false,
            checking: false,
            budgets: false,
            budgets_key: None,
            level_key: None,
            account_order: None,
        }]),
    );
    calls(driver)
}

fn calls(driver: &mut Driver) -> Vec<Request> {
    std::mem::take(driver.calls.as_mut().unwrap())
}

fn read_for(calls: &[Request], key: &DraftKey) -> levels::Read {
    calls
        .iter()
        .find_map(|request| match request {
            Request::Shows(read) if read.key() == key => Some(read.clone()),
            _ => None,
        })
        .unwrap_or_else(|| panic!("expected a show pair for {key:?}, got {calls:?}"))
}

fn schema() -> Schema {
    decode_schema(br#"{"module_id":"a","schema_digest":"example","schema":{"properties":{"limit":{"type":"integer"}}}}"#).unwrap()
}

fn answer_show(read: &levels::Read, half: Half, generation: u64) -> Show {
    let target = read.target(half);
    serde_json::from_value(json!({
        "module_id": read.key().module_id,
        "project_id": target.project_id,
        "through": target.through,
        "base_generation": generation,
        "effective": {"limit": 1},
        "sources": {"/limit": "default"},
        "layers": [],
        "stamped": true
    }))
    .unwrap()
}

fn answer_pair(data: &mut Data, read: &levels::Read, generation: u64) {
    take_shows(
        data,
        read,
        Some(answer_show(read, Half::Shown, generation)),
        Some(answer_show(read, Half::Above, generation)),
    );
}

fn stage(data: &mut Data, key: &DraftKey, value: u64) {
    assert!(
        data.settings
            .draft_forms(key)
            .unwrap()
            .stage("/limit", EditAction::Set(json!(value)))
    );
}

mod personal_proof {
    use super::*;

    /// What was drawn before the settings, the registry, the watch or the
    /// daemon changed, pressed after.
    mod stale_bindings;

    const A: &str = "pj-0123456789abcdef";
    const B: &str = "pj-fedcba9876543210";
    const MODULE: &str = "sample-display-hints";

    fn listing(projects: &[(&str, &str, &str)]) -> Listing {
        let projects: Vec<_> = projects
            .iter()
            .map(|(id, name, workspace)| {
                json!({
                    "projectId": id, "name": name, "workspaceId": workspace
                })
            })
            .collect();
        serde_json::from_value(json!({"projects": projects, "workspaces": [
            {"workspaceId": "W", "name": "Studio"}, {"workspaceId": "X", "name": "Other"}
        ]}))
        .unwrap()
    }

    fn both() -> Listing {
        listing(&[(A, "Atlas Web", "W"), (B, "Atlas Web", "W")])
    }

    fn snapshot(watched: &[(&str, &str)]) -> Modules {
        let row = || {
            json!({"module_id": MODULE, "gated": true, "status": "adopted",
            "approved_generation": 1, "active_generation": 1})
        };
        let mut rows = vec![row()];
        rows.extend(watched.iter().map(|(project, workspace)| {
            let mut row = row();
            row["project_id"] = json!(project);
            row["workspace_id"] = json!(workspace);
            row
        }));
        decode_modules(&serde_json::to_vec(&json!({"stamped": true, "modules": rows})).unwrap())
            .unwrap()
    }

    fn key(id: &str) -> DraftKey {
        DraftKey::personal_project(MODULE, id)
    }

    fn path(id: &str) -> String {
        format!("/maintenance/{id}/enabled")
    }

    fn pair(data: &mut Data, id: &str) {
        let key = key(id);
        let read = levels::Reads::default()
            .begin(key.clone(), None, &[], 0)
            .unwrap();
        let saved = json!({"maintenance": {(id): {"enabled": false}}});
        let mut shown = answer_show(&read, Half::Shown, 1);
        shown.effective = saved.clone();
        shown.sources = BTreeMap::from([(path(id), "user".into())]);
        shown.layers.push(alfonso_core::wire::settings::Layer {
            layer: "user".into(),
            workspace_id: None,
            project_id: None,
            document: saved,
        });
        let mut above = answer_show(&read, Half::Above, 1);
        above.effective = json!({});
        above.sources.clear();
        Driver::sample_shows(data, &key, shown, above);
    }

    fn setup() -> (Driver, Data) {
        let (driver, mut data) = driver();
        take_schema(
            &mut data,
            MODULE.into(),
            Ok(decode_schema(include_bytes!(
                "../../../fixtures/config-settings-v1/schema-display-hints.reply.json"
            ))
            .unwrap()),
        );
        pair(&mut data, A);
        pair(&mut data, B);
        (driver, data)
    }

    fn live(data: &mut Data) {
        take_watch(data, WatchEvent::Resync(snapshot(&[])));
        take_registry(data, Some(both()));
    }

    fn announced_change(
        project: Option<&str>,
        digest: Option<&str>,
        generation: u64,
    ) -> WatchEvent {
        WatchEvent::Change {
            module_id: MODULE.into(),
            project_id: project.map(str::to_owned),
            workspace_id: project.map(|_| "W".into()),
            approved_generation: Some(generation),
            active_generation: Some(generation),
            status: alfonso_core::wire::settings::Status::Adopted,
            status_reason: None,
            schema_digest: digest.map(str::to_owned),
            pending_plan: None,
            file_error: None,
            view_problems: None,
        }
    }

    fn proof(data: &Data, id: &str) -> Option<levels::PersonalProof> {
        Driver::personal_project(data, MODULE, id)
    }

    fn edit(data: &mut Data, press: &levels::PersonalProof, id: &str) -> Option<bool> {
        data.settings_reads
            .levels
            .reads
            .edit_personal(&mut data.settings, press, |forms| {
                forms.stage(&path(id), EditAction::Set(json!(true)))
            })
    }

    fn review(driver: &mut Driver, data: &mut Data, id: &str) -> review::PlanId {
        driver.plan_level(None, data, &key(id), HERE);
        let requests = calls(driver);
        let [
            Request::LevelPlan {
                id: plan,
                bases,
                edits,
            },
        ] = requests.as_slice()
        else {
            panic!("expected one personal plan, got {requests:?}");
        };
        assert_eq!(*bases, BTreeMap::from([(MODULE.to_owned(), 1)]));
        assert_eq!(
            serde_json::to_value(edits).unwrap(),
            json!([{
                "module_id":MODULE, "layer":"user", "path":path(id), "set":true
            }])
        );
        plan.clone()
    }

    fn no_plan(driver: &mut Driver, data: &mut Data, id: &str) {
        driver.plan_level(None, data, &key(id), HERE);
        assert!(calls(driver).is_empty());
    }

    fn open_card(data: &mut Data, plan: &review::PlanId, project: &str) -> Operation {
        let mut answer = everywhere_plan(
            json!([{
                "module_id": MODULE, "project_id": null, "path": path(project),
                "old": {"kind": "value", "value": false}, "old_source": "user",
                "new": {"kind": "value", "value": true}, "new_source": "user",
                "apply": "live", "reasons": []
            }]),
            "sha256:personal",
        );
        answer.raw["plan"]["changeset"]["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] =
            json!(MODULE);
        take_level_plan(data, plan, review::PlanAnswer::Plan(answer));
        approval(data, &key(project)).expect("the matching user-file plan can be approved")
    }

    fn discard_press(data: &Data, key: &DraftKey) -> review::Discard {
        Driver::level_review(data)
            .discard_press(&data.settings, key, HERE)
            .unwrap()
    }

    fn discard(data: &mut Data, press: &review::Discard) -> bool {
        data.settings_reads
            .levels
            .review
            .discard_pressed(&mut data.settings, press, HERE)
    }

    fn dispatch_apply(driver: &mut Driver, data: &mut Data, project: &str) -> review::ApplyId {
        let press = proof(data, project).unwrap();
        assert_eq!(edit(data, &press, project), Some(true));
        let plan = review(driver, data, project);
        let operation = open_card(data, &plan, project);
        let level = &mut data.settings_reads.levels;
        let id = level
            .review
            .apply_sent(&data.settings, &level.reads, &plan, &operation)
            .unwrap();
        level.applying = Some(id.clone());
        driver.send(
            None,
            Request::LevelApply {
                id: id.clone(),
                operation,
            },
        );
        assert!(
            matches!(calls(driver).as_slice(), [Request::LevelApply { id: sent, .. }] if sent == &id)
        );
        id
    }

    fn read_personal(driver: &mut Driver, data: &mut Data, key: &DraftKey) -> levels::Read {
        let requests = poll(driver, data, Some(key), None, false);
        assert!(
            !requests
                .iter()
                .any(|r| matches!(r, Request::LevelApply { .. } | Request::LevelPlan { .. }))
        );
        read_for(&requests, key)
    }

    fn project_key(id: &str) -> DraftKey {
        DraftKey::new(MODULE, Level::Project(id.into()))
    }

    fn mixed() -> (Driver, Data) {
        let (mut driver, mut data) = setup();
        let mut declaration: serde_json::Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/config-settings-v1/schema-display-hints.reply.json"
        ))
        .unwrap();
        declaration["schema_digest"] = json!("mixed");
        declaration["schema"]["x-ck-layers"] = json!(["user", "workspace", "project"]);
        declaration["schema"]["properties"]["limit"] =
            json!({"type":"integer", "minimum":1, "x-ck-layers":["project"]});
        declaration["schema"]["properties"]["items"] = json!({
            "type":"array", "items":{"type":"string"}, "x-ck-layers":["project"]
        });
        let schema = decode_schema(&serde_json::to_vec(&declaration).unwrap()).unwrap();
        take_schema(&mut data, MODULE.into(), Ok(schema));
        live(&mut data);
        for id in [A, B] {
            let key = project_key(id);
            let read = read_personal(&mut driver, &mut data, &key);
            answer_pair(&mut data, &read, 1);
        }
        pair(&mut data, A);
        pair(&mut data, B);
        (driver, data)
    }

    fn display(owner: review::Owner, id: &str, values: bool) -> review::PageDisplay {
        use alfonso_core::panes::settings::Page;
        review::PageDisplay {
            owner,
            visit: 0,
            page: if values {
                Page::Values(MODULE.into(), "/items".into())
            } else {
                Page::Module(MODULE.into())
            },
            level: Level::Project(id.into()),
        }
    }

    fn page_press(data: &Data, display: &review::PageDisplay, key: &DraftKey) -> review::PagePress {
        Driver::level_review(data)
            .page_press(&data.settings, Driver::level_reads(data), display, key)
            .unwrap()
    }

    fn page_edit<R>(
        data: &mut Data,
        display: &review::PageDisplay,
        press: &review::PagePress,
        change: impl FnOnce(&mut editing::DraftForms<'_>) -> R,
    ) -> Option<R> {
        let level = &mut data.settings_reads.levels;
        level
            .review
            .edit_page(&mut data.settings, &level.reads, display, press, change)
    }

    #[test]
    fn settings_reads_interlock_blocks_search_edits_in_both_directions_across_windows() {
        let (mut driver, mut data) = mixed();
        let project = project_key(A);
        let personal = key(A);
        let module = display(HERE, A, false);
        let values = display(review::Owner(2), A, true);
        let personal_press = page_press(&data, &module, &personal);
        let search_destination = page_press(&data, &values, &project);
        assert_eq!(
            page_edit(&mut data, &module, &personal_press, |forms| {
                forms.stage(&path(A), EditAction::Set(json!(true)))
            }),
            Some(true)
        );
        assert_eq!(
            Driver::level_review(&data).page_claim(&data.settings, &project),
            Some(personal.clone())
        );
        assert!(
            data.settings.draft_forms(&project).is_none(),
            "ordinary staging through a search destination must honor the personal claim"
        );
        let after_claim = page_press(&data, &values, &project);
        for press in [&search_destination, &after_claim] {
            assert_eq!(page_edit(&mut data, &values, press, |_| ()), None);
        }
        let plan = review(&mut driver, &mut data, A);
        assert!(data.settings_reads.levels.review.cancel(&plan));
        assert_eq!(
            Driver::level_review(&data).page_claim(&data.settings, &project),
            Some(personal.clone())
        );
        let drop_personal = discard_press(&data, &personal);
        assert!(discard(&mut data, &drop_personal));
        assert_eq!(
            page_edit(&mut data, &values, &search_destination, |_| ()),
            None,
            "a press made before the sibling claimed the page must not revive after Discard"
        );

        let fresh = page_press(&data, &values, &project);
        assert_eq!(
            page_edit(&mut data, &values, &fresh, |forms| forms
                .type_value("/limit", "bad")),
            Some(true)
        );
        assert!(data.settings.drafts[&project].held().is_empty());
        assert!(!data.settings.drafts[&project].issues().is_empty());
        assert_eq!(
            Driver::level_review(&data).page_claim(&data.settings, &project),
            Some(project.clone())
        );
        let blocked = page_press(&data, &module, &personal);
        assert_eq!(page_edit(&mut data, &module, &blocked, |_| ()), None);
        assert!(!data.settings.drafts.contains_key(&personal));
        assert!(Driver::level_review(&data).can_stage(&data.settings, &key(B), HERE));
        assert!(Driver::level_review(&data).can_stage(
            &data.settings,
            &DraftKey::personal_project("another-module", A),
            HERE
        ));
        assert!(calls(&mut driver).is_empty());
    }

    #[test]
    fn settings_reads_interlock_invalidates_open_add_on_sibling_claim() {
        use editing::complete_add::Place;
        let (mut driver, mut data) = mixed();
        let project = project_key(A);
        let other_window = display(review::Owner(2), A, true);
        let add = data
            .settings
            .open_add(0, &project, "/items", Place::List("/items"))
            .unwrap();
        let add_press = page_press(&data, &other_window, &project);
        let proof = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &proof, A), Some(true));
        assert!(!data.settings.add_holds(&add, 0));
        assert!(calls(&mut driver).is_empty());
        let drop_personal = discard_press(&data, &key(A));
        assert!(discard(&mut data, &drop_personal));
        assert!(!data.settings.add_holds(&add, 0));
        assert_eq!(
            page_edit(&mut data, &other_window, &add_press, |_| ()),
            None
        );
        assert!(data.settings.drafts.is_empty());
    }

    #[test]
    fn settings_reads_interlock_owner_visit_revision_and_registry_must_still_match() {
        let (mut driver, mut data) = mixed();
        let project_a = key(A);
        let shown = display(HERE, A, false);
        let second = display(review::Owner(2), A, false);
        let press = page_press(&data, &shown, &project_a);
        let other_project = display(HERE, B, false);
        assert_eq!(page_edit(&mut data, &other_project, &press, |_| ()), None);
        assert_eq!(page_edit(&mut data, &second, &press, |_| ()), None);
        let revisited = review::PageDisplay {
            visit: 2,
            ..shown.clone()
        };
        assert_eq!(page_edit(&mut data, &revisited, &press, |_| ()), None);

        take_registry(&mut data, Some(both()));
        let after_focus = page_press(&data, &second, &project_a);
        assert_eq!(
            page_edit(&mut data, &shown, &press, |forms| {
                forms.stage(&path(A), EditAction::Set(json!(true)))
            }),
            Some(true),
            "the same listing and a press in the owning window still count"
        );
        assert_eq!(page_edit(&mut data, &second, &after_focus, |_| ()), None);
        let next = page_press(&data, &second, &project_a);
        let held = data.settings.drafts[&project_a].clone();
        take_registry(&mut data, None);
        take_registry(&mut data, Some(both()));
        assert_eq!(page_edit(&mut data, &second, &next, |_| ()), None);
        let next = page_press(&data, &second, &project_a);
        take_watch(&mut data, announced_change(None, None, 2));
        take_watch(&mut data, announced_change(None, None, 1));
        assert_eq!(page_edit(&mut data, &second, &next, |_| ()), None);
        assert_eq!(data.settings.drafts[&project_a], held);
        assert!(calls(&mut driver).is_empty());
    }

    #[test]
    fn settings_reads_interlock_notice_does_not_claim_the_page() {
        let (mut driver, mut data) = mixed();
        let ordinary = project_key(A);
        let shown = display(HERE, A, false);
        let ordinary_press = page_press(&data, &shown, &ordinary);
        assert_eq!(
            page_edit(&mut data, &shown, &ordinary_press, |forms| {
                forms.stage("/limit", EditAction::Set(json!(2)))
            }),
            Some(true)
        );
        take_schema(
            &mut data,
            MODULE.into(),
            Ok(decode_schema(include_bytes!(
                "../../../fixtures/config-settings-v1/schema-display-hints.reply.json"
            ))
            .unwrap()),
        );
        assert!(data.settings.drafts[&ordinary].schema_notice().is_some());
        assert_eq!(
            Driver::level_review(&data).page_claim(&data.settings, &ordinary),
            None
        );
        let press = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &press, A), Some(true));
        assert_eq!(
            Driver::level_review(&data).page_claim(&data.settings, &ordinary),
            Some(key(A))
        );
        assert!(calls(&mut driver).is_empty());
    }

    #[test]
    fn settings_reads_interlock_commit_retires_another_views_review_and_late_reads() {
        let (mut driver, mut data) = mixed();
        let press = proof(&data, B).unwrap();
        assert_eq!(edit(&mut data, &press, B), Some(true));
        let other = review(&mut driver, &mut data, B);
        let operation = open_card(&mut data, &other, B);
        data.settings_reads.levels.due.insert(key(B));
        let old = read_personal(&mut driver, &mut data, &key(B));
        let before = data.settings.drafts[&key(B)].clone();
        // A commit to the same user document can arrive from a different
        // view while this review and its refresh are still in flight.
        data.settings_reads
            .levels
            .user_document_changed(&data.settings, MODULE);
        assert!(
            Driver::level_review(&data).unsent().is_none(),
            "a user commit must retire the other view's review immediately"
        );
        let fresh = read_personal(&mut driver, &mut data, &key(B));
        answer_pair(&mut data, &old, 1);
        assert_eq!(
            Driver::level_reads(&data).status(&key(B)),
            levels::Status::Reading
        );
        let level = &mut data.settings_reads.levels;
        assert!(
            level
                .review
                .apply_sent(&data.settings, &level.reads, &other, &operation)
                .is_none()
        );
        answer_pair(&mut data, &fresh, 1);
        assert_eq!(
            Driver::level_reads(&data).status(&key(B)),
            levels::Status::Ready
        );
        assert_eq!(data.settings.drafts[&key(B)], before);
        let level = &mut data.settings_reads.levels;
        assert!(
            level
                .review
                .apply_sent(&data.settings, &level.reads, &other, &operation)
                .is_none()
        );
        assert!(calls(&mut driver).is_empty());
    }

    #[test]
    fn settings_reads_interlock_a_lost_user_apply_retires_another_projects_held_edit() {
        let (mut driver, mut data) = mixed();
        let b = project_key(B);
        let window = display(review::Owner(2), B, false);
        let old = page_press(&data, &window, &b);
        let id = dispatch_apply(&mut driver, &mut data, A);
        take_level_apply(&mut data, &id, review::ApplyAnswer::Lost);
        assert!(Driver::level_review(&data).locked(id.key()));
        assert!(page_edit(&mut data, &window, &old, |_| ()).is_none());
        let reads = poll(&mut driver, &mut data, Some(&b), None, false);
        assert!(
            !reads
                .iter()
                .any(|r| matches!(r, Request::LevelPlan { .. } | Request::LevelApply { .. }))
        );
        let refreshed = read_for(&reads, &b);
        answer_pair(&mut data, &refreshed, 1);
        assert!(page_edit(&mut data, &window, &old, |_| ()).is_none());
        let fresh = page_press(&data, &window, &b);
        assert_eq!(
            page_edit(&mut data, &window, &fresh, |forms| {
                forms.stage("/limit", EditAction::Set(json!(7)))
            }),
            Some(true)
        );
        assert!(data.settings.drafts.contains_key(&key(A)));
        assert!(calls(&mut driver).is_empty());
    }

    #[test]
    fn settings_reads_interlock_save_releases_claim_and_rereads_user_document_readers() {
        let (mut driver, mut data) = mixed();
        let project = project_key(A);
        let press = proof(&data, B).unwrap();
        assert_eq!(edit(&mut data, &press, B), Some(true));
        let b_draft = data.settings.drafts[&key(B)].clone();
        let id = dispatch_apply(&mut driver, &mut data, A);
        assert_eq!(
            Driver::level_review(&data).page_claim(&data.settings, &project),
            Some(key(A))
        );
        take_level_apply(&mut data, &id, review::ApplyAnswer::Applied);
        assert_eq!(
            Driver::level_review(&data).page_claim(&data.settings, &project),
            None
        );
        assert_eq!(data.settings.drafts[&key(B)], b_draft);
        let requests = poll(&mut driver, &mut data, Some(&project), None, false);
        for key in [&project, &key(A), &key(B)] {
            read_for(&requests, key);
        }
        assert!(
            !requests
                .iter()
                .any(|r| matches!(r, Request::LevelPlan { .. } | Request::LevelApply { .. }))
        );
    }

    #[test]
    fn settings_reads_personal_resync_with_pending_schema_blocks_authority_until_matching_reply() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let press = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &press, A), Some(true));
        let before = data.settings.drafts[&key(A)].clone();
        let plan = review(&mut driver, &mut data, A);
        let operation = open_card(&mut data, &plan, A);
        let mut announced = snapshot(&[]);
        announced.modules[0].schema_digest = Some("new-declaration".into());
        take_watch(&mut data, WatchEvent::Resync(announced));
        assert!(
            proof(&data, A).is_none(),
            "the watch announced a schema we haven't read"
        );
        assert!(Driver::level_review(&data).unsent().is_none());
        assert_eq!(edit(&mut data, &press, A), None);
        no_plan(&mut driver, &mut data, A);
        let level = &mut data.settings_reads.levels;
        assert!(
            level
                .review
                .apply_sent(&data.settings, &level.reads, &plan, &operation)
                .is_none()
        );

        take_schema(&mut data, MODULE.into(), Err("read failed".into()));
        assert!(proof(&data, A).is_none());
        no_plan(&mut driver, &mut data, A);
        assert_eq!(data.settings.drafts[&key(A)], before);

        let mut next = data.settings.schemas[MODULE].as_ref().unwrap().clone();
        next.schema_digest = "new-declaration".into();
        take_schema(&mut data, MODULE.into(), Ok(next));
        assert!(proof(&data, A).is_some());
        assert_eq!(edit(&mut data, &press, A), None);
        assert_eq!(data.settings.drafts[&key(A)], before);
        let fresh = review(&mut driver, &mut data, A);
        assert_ne!(fresh, plan);
        open_card(&mut data, &fresh, A);
    }

    #[test]
    fn settings_reads_personal_schema_change_and_return_still_retires_held_press() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let digest = data.settings.schemas[MODULE]
            .as_ref()
            .unwrap()
            .schema_digest
            .clone();
        take_watch(&mut data, announced_change(None, Some(&digest), 1));
        let press = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &press, A), Some(true));

        take_watch(&mut data, announced_change(None, Some("unmarked"), 1));
        assert!(proof(&data, A).is_none());
        no_plan(&mut driver, &mut data, A);
        take_watch(&mut data, announced_change(None, Some(&digest), 1));
        assert!(proof(&data, A).is_some());
        assert_eq!(
            edit(&mut data, &press, A),
            None,
            "a restored digest revived a held press"
        );
        let fresh = proof(&data, A).unwrap();
        let plan = review(&mut driver, &mut data, A);
        open_card(&mut data, &plan, A);

        take_watch(&mut data, announced_change(None, Some(&digest), 1));
        assert_eq!(proof(&data, A).as_ref(), Some(&fresh));
        assert!(approval(&data, &key(A)).is_some());
        let mut rows = snapshot(&[(B, "W")]);
        rows.modules[0].schema_digest = Some(digest);
        take_watch(&mut data, WatchEvent::Resync(rows));
        take_watch(
            &mut data,
            announced_change(Some(B), Some("project-file-only"), 1),
        );
        assert_eq!(proof(&data, A).as_ref(), Some(&fresh));
        assert!(approval(&data, &key(A)).is_some());

        take_watch(&mut data, announced_change(None, None, 1));
        assert!(
            proof(&data, A).is_some(),
            "an omitted digest is not a mismatch"
        );
    }

    #[test]
    fn settings_reads_personal_review_requires_the_approved_generation_of_its_user_pair() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let press = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &press, A), Some(true));
        let before = data.settings.drafts[&key(A)].clone();
        take_watch(&mut data, announced_change(None, None, 2));
        assert_eq!(edit(&mut data, &press, A), None);
        no_plan(&mut driver, &mut data, A);
        assert_eq!(data.settings.drafts[&key(A)], before);
        take_watch(&mut data, announced_change(None, None, 1));
        review(&mut driver, &mut data, A);
    }

    #[test]
    fn settings_reads_personal_discard_rejects_replaced_revision_during_listing_loss() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        for id in [A, B] {
            let press = proof(&data, id).unwrap();
            assert_eq!(edit(&mut data, &press, id), Some(true));
        }
        let old = discard_press(&data, &key(A));
        let before = data.settings.drafts[&key(A)].clone();
        let proof = proof(&data, A).unwrap();
        assert_eq!(
            data.settings_reads
                .levels
                .reads
                .edit_personal(&mut data.settings, &proof, |forms| {
                    forms.revert(&path(A));
                }),
            Some(())
        );
        assert_eq!(edit(&mut data, &proof, A), Some(true));
        assert_eq!(data.settings.drafts[&key(A)], before);
        take_registry(&mut data, None);
        let other = data.settings.drafts[&key(B)].clone();
        assert!(
            !discard(&mut data, &old),
            "old Discard removed an identical replacement draft"
        );
        assert_eq!(data.settings.drafts[&key(A)], before);
        let fresh = discard_press(&data, &key(A));
        assert!(!data.settings_reads.levels.review.discard_pressed(
            &mut data.settings,
            &fresh,
            review::Owner(2),
        ));
        assert!(discard(&mut data, &fresh));
        assert!(!data.settings.drafts.contains_key(&key(A)));
        assert_eq!(data.settings.drafts[&key(B)], other);
        assert!(calls(&mut driver).is_empty());
    }

    #[test]
    fn settings_reads_personal_stranded_apply_success_clears_the_draft() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let press = proof(&data, B).unwrap();
        assert_eq!(edit(&mut data, &press, B), Some(true));
        let other = data.settings.drafts[&key(B)].held().to_vec();
        let id = dispatch_apply(&mut driver, &mut data, A);
        take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
        let press = discard_press(&data, id.key());
        assert!(Driver::level_review(&data).locked(id.key()));
        assert!(!discard(&mut data, &press));
        take_level_apply(&mut data, &id, review::ApplyAnswer::Applied);
        assert!(!data.settings.drafts.contains_key(id.key()));
        assert_eq!(data.settings.drafts[&key(B)].held(), other);
        assert!(!discard(&mut data, &press));
        assert!(!Driver::level_review(&data).locked(id.key()));
        let read = read_personal(&mut driver, &mut data, id.key());
        answer_pair(&mut data, &read, 2);
        assert!(!data.settings.drafts.contains_key(id.key()));
    }

    #[test]
    fn settings_reads_personal_stranded_lost_apply_waits_for_a_fresh_pair() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let id = dispatch_apply(&mut driver, &mut data, A);
        let old = read_personal(&mut driver, &mut data, id.key());
        take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
        take_level_apply(&mut data, &id, review::ApplyAnswer::Lost);
        let press = discard_press(&data, id.key());
        assert!(!discard(&mut data, &press));
        connection_changed(&mut data, &ConnectionState::Restored { epoch: 5 });
        let current = read_personal(&mut driver, &mut data, id.key());
        answer_pair(&mut data, &old, 1);
        assert!(Driver::level_review(&data).locked(id.key()));
        assert!(!discard(&mut data, &press));
        answer_pair(&mut data, &current, 2);
        assert!(
            !Driver::level_review(&data).locked(id.key()),
            "late pre-loss reply stole the read-again slot"
        );
        assert!(data.settings.drafts[id.key()].personal_stranded());
        assert_eq!(
            Driver::level_review(&data).notice(id.key()),
            Some(words::APPLY_NO_REPLY)
        );
        live(&mut data);
        assert!(proof(&data, A).is_none());
        no_plan(&mut driver, &mut data, A);
        let fresh = discard_press(&data, id.key());
        assert!(discard(&mut data, &fresh));
        assert!(proof(&data, A).is_some());
        assert!(calls(&mut driver).is_empty());
    }

    #[test]
    fn settings_reads_personal_stranded_base_refusal_requires_read_again_before_discard() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let id = dispatch_apply(&mut driver, &mut data, A);
        let old = read_personal(&mut driver, &mut data, id.key());
        take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
        take_level_apply(&mut data, &id, review::ApplyAnswer::BaseChanged);
        let press = discard_press(&data, id.key());
        assert_eq!(
            Driver::level_review(&data).available(
                &data.settings,
                Driver::level_reads(&data),
                id.key(),
                HERE
            ),
            Err(review::Waiting::BaseChanged)
        );
        assert!(
            !discard(&mut data, &press),
            "Discard bypassed the required read-again"
        );
        answer_pair(&mut data, &old, 1);
        assert!(!discard(&mut data, &press));
        let current = read_personal(&mut driver, &mut data, id.key());
        take_shows(&mut data, &current, None, None);
        assert!(!discard(&mut data, &press));
        Shown::quiet(&mut data.settings_reads)
            .levels
            .due
            .insert(id.key().clone());
        let retry = read_personal(&mut driver, &mut data, id.key());
        answer_pair(&mut data, &retry, 2);
        assert!(data.settings.drafts[id.key()].personal_stranded());
        let fresh = discard_press(&data, id.key());
        assert!(discard(&mut data, &fresh));
    }

    #[test]
    fn settings_reads_personal_refused_apply_does_not_restore_retired_review() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let id = dispatch_apply(&mut driver, &mut data, A);
        take_registry(&mut data, None);
        take_registry(&mut data, Some(both()));
        assert!(Driver::level_review(&data).locked(id.key()));
        take_level_apply(
            &mut data,
            &id,
            review::ApplyAnswer::Refused("not saved".into()),
        );
        assert!(Driver::level_review(&data).unsent().is_none());
        assert!(!data.settings.drafts[id.key()].personal_stranded());
        review(&mut driver, &mut data, A);
    }

    #[test]
    fn settings_reads_personal_stranding_needs_no_open_review_and_discard_releases_only_that_id() {
        let transitions: [fn(&mut Data); 3] = [
            |data| take_registry(data, Some(listing(&[(B, "Atlas Web", "W")]))),
            |data| {
                take_registry(
                    data,
                    Some(listing(&[(A, "Atlas Web", "X"), (B, "Atlas Web", "W")])),
                )
            },
            |data| take_watch(data, WatchEvent::Resync(snapshot(&[(A, "X")]))),
        ];
        for transition in transitions {
            let (mut driver, mut data) = setup();
            live(&mut data);
            let old = proof(&data, A).unwrap();
            let other = proof(&data, B).unwrap();
            assert_eq!(edit(&mut data, &old, A), Some(true));
            assert_eq!(edit(&mut data, &other, B), Some(true));
            transition(&mut data);
            live(&mut data);
            assert!(data.settings.drafts[&key(A)].personal_stranded());
            assert_eq!(
                data.settings.drafts[&key(A)].personal_label(),
                Some(old.label())
            );
            assert!(data.settings.draft_forms(&key(A)).is_none());
            assert_eq!(edit(&mut data, &old, A), None);
            assert!(!data.settings.drafts[&key(B)].personal_stranded());
            no_plan(&mut driver, &mut data, A);
            let press = discard_press(&data, &key(A));
            assert!(discard(&mut data, &press));
            assert!(data.settings.drafts.contains_key(&key(B)));
            let fresh = proof(&data, A).unwrap();
            assert_eq!(edit(&mut data, &fresh, A), Some(true));
            review(&mut driver, &mut data, A);
        }
    }

    fn unmarked_schema() -> Schema {
        let mut raw: Value = serde_json::from_slice(include_bytes!(
            "../../../fixtures/config-settings-v1/schema-display-hints.reply.json"
        ))
        .unwrap();
        raw["schema_digest"] = json!("unmarked");
        raw["schema"]["properties"]["maintenance"]
            .as_object_mut()
            .unwrap()
            .remove("x-ck-key-kind");
        decode_schema(&serde_json::to_vec(&raw).unwrap()).unwrap()
    }

    #[test]
    fn settings_reads_personal_gaining_mark_invalidates_ordinary_sets_and_removes() {
        for (path, action) in [
            (path(A), EditAction::Set(json!(true))),
            (format!("/maintenance/{A}"), EditAction::Remove),
        ] {
            let (mut driver, mut data) = setup();
            let marked = data.settings.schemas[MODULE].as_ref().unwrap().clone();
            take_schema(&mut data, MODULE.into(), Ok(unmarked_schema()));
            live(&mut data);
            let ordinary = DraftKey::new(MODULE, Level::User);
            let saved = data.settings.show_pairs[&key(A)].clone();
            Driver::sample_shows(&mut data, &ordinary, saved.shown, saved.above);
            let mut forms = data.settings.draft_forms(&ordinary).unwrap();
            assert!(forms.stage(&path, action.clone()));
            assert!(forms.stage("/idle_timeout", EditAction::Set(json!(42))));
            driver.plan_level(None, &mut data, &ordinary, HERE);
            let requests = calls(&mut driver);
            let [Request::LevelPlan { id, edits, .. }] = requests.as_slice() else {
                panic!("expected one ordinary plan, got {requests:?}");
            };
            let expected = match action {
                EditAction::Set(value) => {
                    json!({"module_id": MODULE, "layer": "user", "path": path, "set": value})
                }
                EditAction::Remove => {
                    json!({"module_id": MODULE, "layer": "user", "path": path, "remove": true})
                }
            };
            assert_eq!(
                serde_json::to_value(edits).unwrap(),
                json!([
                    expected,
                    {"module_id": MODULE, "layer": "user", "path": "/idle_timeout", "set": 42}
                ])
            );
            take_schema(&mut data, MODULE.into(), Ok(marked));
            assert_eq!(
                Driver::level_review(&data).set_aside(&ordinary),
                Some(words::PLAN_MISMATCH)
            );
            let draft = &data.settings.drafts[&ordinary];
            assert_eq!(draft.schema_dropped(), 1);
            assert_eq!(
                draft.held(),
                &[ordinary.edit("/idle_timeout".into(), EditAction::Set(json!(42)))]
            );
            assert!(!data.settings.drafts.contains_key(&key(A)));
            take_level_plan(
                &mut data,
                id,
                review::PlanAnswer::Plan(everywhere_plan(json!([]), "sha256:old-ordinary")),
            );
            assert!(Driver::level_review(&data).unsent().is_none());
            assert!(approval(&data, &ordinary).is_none());
            assert!(calls(&mut driver).is_empty());
            take_schema(&mut data, MODULE.into(), Ok(unmarked_schema()));
            assert!(data.settings.drafts[&ordinary].change_at(&path).is_none());
        }
    }

    #[test]
    fn settings_reads_personal_losing_mark_does_not_replay_a_draft_or_old_press() {
        let (mut driver, mut data) = setup();
        let marked = data.settings.schemas[MODULE].as_ref().unwrap().clone();
        live(&mut data);
        let press = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &press, A), Some(true));
        let plan = review(&mut driver, &mut data, A);
        open_card(&mut data, &plan, A);
        take_schema(&mut data, MODULE.into(), Err("read failed".into()));
        assert_eq!(Driver::level_review(&data).unsent(), Some(&plan));
        take_schema(&mut data, MODULE.into(), Ok(unmarked_schema()));
        assert!(Driver::level_review(&data).unsent().is_none());
        assert_eq!(
            Driver::level_review(&data).set_aside(&key(A)),
            Some(words::PLAN_MISMATCH)
        );
        assert_eq!(data.settings.drafts[&key(A)].schema_dropped(), 1);
        assert!(data.settings.drafts[&key(A)].held().is_empty());
        assert!(
            !data
                .settings
                .drafts
                .contains_key(&DraftKey::new(MODULE, Level::User))
        );
        no_plan(&mut driver, &mut data, A);
        take_schema(&mut data, MODULE.into(), Ok(marked));
        assert_eq!(
            edit(&mut data, &press, A),
            None,
            "old edit press survived the schema round trip"
        );
        assert!(data.settings.drafts[&key(A)].change_at(&path(A)).is_none());
        no_plan(&mut driver, &mut data, A);
    }

    #[test]
    fn settings_reads_personal_watch_end_needs_new_snapshot_and_listing_and_retires_authority() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let press = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &press, A), Some(true));
        let plan = review(&mut driver, &mut data, A);
        let operation = open_card(&mut data, &plan, A);
        let generation = data.settings_reads.watch_generation;
        take_watch_end(&mut data, generation);
        assert!(
            proof(&data, A).is_none(),
            "a stopped watch still authorized the selected project"
        );
        assert!(Driver::level_review(&data).unsent().is_none());
        assert!(
            data.settings.modules.as_ref().unwrap().is_ok(),
            "keep the last good module list"
        );
        assert_eq!(
            data.settings.drafts[&key(A)].personal_label(),
            Some("Studio / Atlas Web")
        );
        let before = data.settings.drafts[&key(A)].clone();
        take_registry(&mut data, Some(both()));
        take_modules(&mut data, snapshot(&[]));
        assert!(
            proof(&data, A).is_none(),
            "a one-shot list is not a live watch snapshot"
        );
        no_plan(&mut driver, &mut data, A);
        take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
        assert!(proof(&data, A).is_some());
        {
            let level = &mut Shown::quiet(&mut data.settings_reads).levels;
            assert!(
                level
                    .review
                    .apply_sent(&data.settings, &level.reads, &plan, &operation)
                    .is_none()
            );
        }
        assert_eq!(
            edit(&mut data, &press, A),
            None,
            "old press after identical recovery"
        );
        assert_eq!(data.settings.drafts[&key(A)], before);
        assert_ne!(review(&mut driver, &mut data, A), plan);
    }

    #[test]
    fn settings_reads_personal_late_watch_end_and_pre_loss_registry_reply_do_not_count() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let selected = DraftKey::new(MODULE, Level::Project(A.into()));
        poll(&mut driver, &mut data, Some(&selected), None, false);
        Shown::quiet(&mut data.settings_reads).levels.registry.due = true;
        assert!(
            poll(&mut driver, &mut data, Some(&selected), None, false).contains(&Request::Registry)
        );
        let old_attempt = driver.registry_attempt;
        let old_watch = driver.watch_generation;
        take_watch_end(&mut data, old_watch);
        let new_watch = Shown::quiet(&mut data.settings_reads).next_watch();
        take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
        take_current_registry(&mut data, old_attempt, Some(both()));
        assert!(
            proof(&data, A).is_none(),
            "the pre-loss listing was accepted"
        );
        assert!(
            poll(&mut driver, &mut data, Some(&selected), None, false).contains(&Request::Registry)
        );
        take_current_registry(&mut data, driver.registry_attempt, Some(both()));
        let current = proof(&data, A).unwrap();
        take_watch_end(&mut data, old_watch);
        assert_ne!(old_watch, new_watch);
        assert_eq!(proof(&data, A).as_ref(), Some(&current));
    }

    #[test]
    fn settings_reads_personal_failed_registry_keeps_the_label_but_not_the_review() {
        let (mut driver, mut data) = setup();
        take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
        assert!(proof(&data, A).is_none(), "no listing yet");
        take_registry(&mut data, Some(both()));
        let press = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &press, A), Some(true));
        review(&mut driver, &mut data, A);
        take_registry(&mut data, None);
        let (listing, failed) = Driver::level_registry(&data);
        assert!(listing.is_some() && failed);
        assert!(proof(&data, A).is_none());
        assert!(Driver::level_review(&data).unsent().is_none());
        no_plan(&mut driver, &mut data, A);
        let held = &data.settings.drafts[&key(A)];
        assert!(!held.personal_stranded());
        assert_eq!(held.personal_label(), Some("Studio / Atlas Web"));
        let before = held.clone();
        take_registry(&mut data, Some(both()));
        assert_eq!(
            edit(&mut data, &press, A),
            None,
            "old press after listing failure"
        );
        assert_eq!(data.settings.drafts[&key(A)], before);
        review(&mut driver, &mut data, A);
    }

    #[test]
    fn settings_reads_personal_identical_listing_keeps_review_but_numbering_change_retires_it() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let press = proof(&data, A).unwrap();
        take_registry(&mut data, Some(both()));
        assert_eq!(edit(&mut data, &press, A), Some(true));
        let plan = review(&mut driver, &mut data, A);
        let serial = data.settings_reads.levels.registry.serial;
        take_registry(&mut data, Some(both()));
        assert!(data.settings_reads.levels.registry.serial > serial);
        assert_eq!(Driver::level_review(&data).unsent(), Some(&plan));
        assert_eq!(proof(&data, A).as_ref(), Some(&press));
        take_registry(
            &mut data,
            Some(listing(&[(B, "Atlas Web", "W"), (A, "Atlas Web", "W")])),
        );
        assert!(Driver::level_review(&data).unsent().is_none());
        assert_eq!(
            edit(&mut data, &press, A),
            None,
            "old press under the old label"
        );
        let held = &data.settings.drafts[&key(A)];
        assert_eq!(held.personal_label(), Some("Studio / Atlas Web (2)"));
        assert!(!held.personal_stranded());
        assert_eq!(held.held()[0].path, path(A));
        assert_ne!(review(&mut driver, &mut data, A), plan);
    }

    #[test]
    fn settings_reads_personal_same_name_replacement_never_revives_the_old_draft() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let press = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &press, A), Some(true));
        review(&mut driver, &mut data, A);
        take_registry(&mut data, Some(listing(&[(B, "Atlas Web", "W")])));
        assert!(proof(&data, A).is_none());
        assert_eq!(proof(&data, B).unwrap().label(), press.label());
        assert_eq!(
            edit(&mut data, &press, B),
            None,
            "press for the removed project"
        );
        assert!(Driver::level_review(&data).unsent().is_none());
        take_registry(&mut data, Some(both()));
        assert!(data.settings.drafts[&key(A)].personal_stranded());
        assert!(proof(&data, A).is_none());
        no_plan(&mut driver, &mut data, A);
        assert!(!data.settings.drafts.contains_key(&key(B)));
    }

    #[test]
    fn settings_reads_personal_contradiction_strands_only_its_project() {
        let (mut driver, mut data) = setup();
        live(&mut data);
        for id in [A, B] {
            let press = proof(&data, id).unwrap();
            assert_eq!(edit(&mut data, &press, id), Some(true));
        }
        review(&mut driver, &mut data, B);
        take_watch(&mut data, WatchEvent::Resync(snapshot(&[(B, "X")])));
        assert!(Driver::level_review(&data).unsent().is_none());
        assert!(data.settings.drafts[&key(B)].personal_stranded());
        assert!(!data.settings.drafts[&key(A)].personal_stranded());
        review(&mut driver, &mut data, A);
        take_watch(&mut data, WatchEvent::Resync(snapshot(&[])));
        assert!(proof(&data, B).is_none());
        no_plan(&mut driver, &mut data, B);
    }

    #[test]
    fn settings_reads_personal_rechecks_document_after_connection_replacement_and_strands_on_remapping()
     {
        let (mut driver, mut data) = setup();
        live(&mut data);
        let press = proof(&data, A).unwrap();
        assert_eq!(edit(&mut data, &press, A), Some(true));
        connection_changed(&mut data, &ConnectionState::Restored { epoch: 7 });
        assert!(proof(&data, A).is_none());
        live(&mut data);
        assert!(proof(&data, A).is_some());
        no_plan(&mut driver, &mut data, A);
        pair(&mut data, A);
        review(&mut driver, &mut data, A);
        take_registry(
            &mut data,
            Some(listing(&[(A, "Atlas Web", "X"), (B, "Atlas Web", "W")])),
        );
        assert!(Driver::level_review(&data).unsent().is_none());
        assert!(data.settings.drafts[&key(A)].personal_stranded());
        assert_eq!(
            data.settings.drafts[&key(A)].personal_label(),
            Some("Studio / Atlas Web")
        );
        no_plan(&mut driver, &mut data, A);
    }
}

#[test]
fn settings_reads_watch_refreshes_shown_and_hidden_drafts_for_project_changes() {
    let (mut driver, mut data) = driver();
    take_schema(&mut data, "a".into(), Ok(schema()));
    let user = DraftKey::new("a", Level::User);
    let workspace = DraftKey::new("a", Level::Workspace("W".into()));
    let project = DraftKey::new("a", Level::Project("B".into()));
    let opening = poll(&mut driver, &mut data, Some(&workspace), None, false);
    assert!(opening.contains(&Request::Registry));
    assert!(
        !opening
            .iter()
            .any(|request| matches!(request, Request::Shows(_)))
    );
    take_registry(
        &mut data,
        Some(
            serde_json::from_value(json!({"projects": [
                {"projectId": "A", "workspaceId": "W", "name": "First"},
                {"projectId": "B", "workspaceId": "W", "name": "Opening project"}
            ]}))
            .unwrap(),
        ),
    );
    for key in [&workspace, &project, &user] {
        let requests = poll(&mut driver, &mut data, Some(key), None, false);
        let read = read_for(&requests, key);
        let expected = match key.level {
            Level::Workspace(_) => (Some("B"), Some("workspace"), Some("user")),
            Level::Project(_) => (Some("B"), None, Some("workspace")),
            Level::User => (None, None, Some("fleet")),
        };
        assert_eq!(
            read.target(Half::Shown),
            &ShowTarget {
                project_id: expected.0.map(str::to_owned),
                through: expected.1
            }
        );
        assert_eq!(
            read.target(Half::Above),
            &ShowTarget {
                project_id: expected.0.map(str::to_owned),
                through: expected.2
            }
        );
        answer_pair(&mut data, &read, 5);
    }
    stage(&mut data, &workspace, 3);
    stage(&mut data, &project, 4);
    let change = alfonso_core::wire::settings::decode_watch(include_bytes!(
        "../../../fixtures/config-settings-v1/project-watch.change.json"
    ))
    .unwrap()
    .unwrap();
    assert!(matches!(
        change,
        WatchEvent::Change {
            project_id: Some(_),
            ..
        }
    ));
    take_watch(&mut data, change);
    let requests = poll(&mut driver, &mut data, Some(&user), None, false);
    let read_keys: BTreeSet<_> = requests
        .iter()
        .filter_map(|request| match request {
            Request::Shows(read) => Some(read.key().clone()),
            _ => None,
        })
        .collect();
    assert_eq!(
        read_keys,
        BTreeSet::from([user.clone(), workspace, project]),
        "a project change must re-read every draft of the module as well as the shown level"
    );
    let read = read_for(&requests, &user);
    answer_pair(&mut data, &read, 4);
    assert_eq!(
        Driver::level_reads(&data)
            .shown(&data.settings, &user)
            .unwrap()
            .base_generation,
        5
    );
    assert!(
        Driver::level_reads(&data)
            .pair(&data.settings, &user)
            .is_none()
    );
}

/// Without the description of its settings a module's page has nothing to
/// show. One that couldn't be read is asked for again as its page opens,
/// and while it stays open after a pause that grows, never at every poll.
#[test]
fn a_description_that_couldnt_be_read_is_asked_for_again_while_its_page_shows() {
    let (mut driver, mut data) = driver();
    let page = DraftKey::new("a", Level::User);
    let page = Some(&page);
    let mut asked = |data: &mut Data, page: Option<&DraftKey>, after: u64| {
        driver.now = driver.now.map(|now| now + Duration::from_secs(after));
        let batch = poll(&mut driver, data, page, None, false);
        let schemas = batch
            .iter()
            .filter(|request| matches!(request, Request::Schema(_)));
        schemas.count()
    };
    let refuse = |data: &mut Data, why: &str| {
        take_schema(data, "a".into(), Err(why.into()));
        assert_eq!(data.settings.schemas["a"], Err(why.to_owned()));
    };
    assert_eq!(asked(&mut data, page, 0), 1);
    refuse(
        &mut data,
        "AI Model Routing isn\u{2019}t running right now.",
    );
    assert_eq!(asked(&mut data, page, 0), 0, "asked again at once");
    assert_eq!(asked(&mut data, page, 29), 0);
    assert_eq!(asked(&mut data, page, 1), 1);
    // The words follow the last refusal, and the pause grows.
    refuse(
        &mut data,
        "AI Model Routing couldn\u{2019}t give its settings.",
    );
    assert_eq!(asked(&mut data, page, 0), 0);
    assert_eq!(asked(&mut data, page, 59), 0);
    assert_eq!(asked(&mut data, page, 1), 1);
    refuse(&mut data, "AI Model Routing didn\u{2019}t answer in time.");
    assert_eq!(asked(&mut data, page, 1), 0);
    assert_eq!(asked(&mut data, None, 1), 0);
    assert_eq!(asked(&mut data, page, 1), 1, "opening the page asks");
    take_schema(&mut data, "a".into(), Ok(schema()));
    assert_eq!(asked(&mut data, page, 10_000), 0);
    assert_eq!(asked(&mut data, None, 1), 0);
    assert_eq!(asked(&mut data, page, 1), 0, "it is held now");
}

/// Without settings protection the service knows a module's settings only
/// while it runs. One that starts under its open page is asked at once,
/// also when it started before the refusal came.
#[test]
fn a_description_is_asked_for_again_as_its_module_starts() {
    let (mut driver, mut data) = driver();
    let page = DraftKey::new("a", Level::User);
    let mut asked = |data: &mut Data, after: u64| {
        driver.now = driver.now.map(|now| now + Duration::from_secs(after));
        let batch = poll(&mut driver, data, Some(&page), None, false);
        batch.contains(&Request::Schema("a".into()))
    };
    let lists = |data: &mut Data, state: &str| {
        let list = json!({"op": "catalog.list", "generation": 3, "modules": [{
            "module_id": "a", "roles": [], "control_ops": [], "state": state,
            "ready": state == "running", "nonce_verified": true,
        }]});
        let list = serde_json::from_value(list).unwrap();
        let names = alfonso_core::wire::health::ModuleNames::from_catalog(&list);
        data.apply_module_names(names);
    };
    let refuse = |data: &mut Data| {
        let why = alfonso_core::wire::settings::NO_DESCRIPTION;
        take_schema(data, "a".into(), Err(why.into()));
    };
    lists(&mut data, "stopped");
    assert!(asked(&mut data, 0));
    refuse(&mut data);
    assert!(!asked(&mut data, 0), "it still isn't running");
    lists(&mut data, "running");
    assert!(asked(&mut data, 0));
    refuse(&mut data);
    assert!(!asked(&mut data, 0), "it runs and has no settings");

    lists(&mut data, "stopped");
    assert!(!asked(&mut data, 0));
    assert!(asked(&mut data, 1_000));
    lists(&mut data, "running");
    refuse(&mut data);
    assert!(asked(&mut data, 0), "it started while it was asked");
}

#[test]
fn settings_reads_schema_roster_and_vault_inventory_have_independent_demands() {
    let (mut driver, mut data) = driver();
    let mut sample: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-settings-v1/modules.reply.json"
    ))
    .unwrap();
    let rows = sample["modules"].as_array_mut().unwrap();
    let mut row = rows
        .iter()
        .find(|row| row["module_id"] == "sample-reader")
        .unwrap()
        .clone();
    row["gated"] = json!(false);
    for id in ["b", "c", "d", "e", "f"] {
        row["module_id"] = json!(id);
        rows.push(row.clone());
    }
    let roster = decode_modules(&serde_json::to_vec(&sample).unwrap()).unwrap();
    let listed: HashSet<_> = roster
        .modules
        .iter()
        .map(|row| row.module_id.clone())
        .collect();
    take_modules(&mut data, roster);
    let mut requested = HashSet::new();
    for count in [4, 3, 0] {
        let batch = poll(&mut driver, &mut data, None, None, false);
        assert_eq!(batch.len(), count);
        for request in batch {
            let Request::Schema(module) = request else {
                panic!("a list needs only schemas, got {request:?}")
            };
            assert!(requested.insert(module.clone()));
            take_schema(&mut data, module, Err(rules::UNREADABLE.into()));
        }
    }
    assert!(!listed.is_empty());
    assert_eq!(requested, listed);
    let key = DraftKey::new("sample-reader", Level::User);
    let batch = poll(
        &mut driver,
        &mut data,
        Some(&key),
        Some("/credential"),
        false,
    );
    assert!(batch.contains(&Request::Connectors));
    let key_value = json!({"vault_ref": "apikey:openai"});
    take_connectors(
        &mut data,
        decode_list(include_bytes!(
            "../../../fixtures/connectors-v1/inventory.json"
        ))
        .map_err(|_| ()),
    );
    assert_eq!(
        data.settings.credential_keys.line(Some(&key_value)),
        setup::KeyLine::Key {
            text: Some("OpenAI (API Key)"),
            warning: None,
            can_pick: true,
        }
    );
    assert!(
        !poll(
            &mut driver,
            &mut data,
            Some(&key),
            Some("/credential"),
            false
        )
        .contains(&Request::Connectors)
    );
    Shown::quiet(&mut data.settings_reads).levels.vault_due = true;
    assert!(
        poll(
            &mut driver,
            &mut data,
            Some(&key),
            Some("/credential"),
            false
        )
        .contains(&Request::Connectors)
    );
    take_connectors(&mut data, Err(()));
    assert_eq!(
        data.settings.credential_keys.line(Some(&key_value)),
        setup::KeyLine::Key {
            text: Some("OpenAI (API Key)"),
            warning: Some(words::VAULT_FAILED),
            can_pick: true,
        }
    );
}

fn plan(driver: &mut Driver, data: &mut Data, key: &DraftKey) -> review::PlanId {
    driver.plan_level(None, data, key, HERE);
    let requests = calls(driver);
    let [Request::LevelPlan { id, bases, edits }] = requests.as_slice() else {
        panic!("expected one level-aware plan, got {requests:?}");
    };
    assert_eq!(&id.key, key);
    assert_eq!(bases.get("a"), Some(&5));
    assert_eq!(
        serde_json::to_value(edits).unwrap(),
        json!([
            {"module_id": "a", "layer": "project", "project_id": "B", "path": "/limit", "set": 7}
        ])
    );
    id.clone()
}

/// A plan for the project draft these tests hold: `/limit` from the
/// default 1 to 7 in project B. It keeps the pinned workspace plan's
/// envelope with its rows replaced and its one file write retargeted at
/// project B's file; no project-layer edit plan is pinned yet.
fn plan_reply() -> PlanView {
    project_plan("a", "B")
}

/// [`plan_reply`] for `module`'s `/limit` in `project`.
fn project_plan(module: &str, project: &str) -> PlanView {
    let mut fixture: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-settings-v1/project-plan-edit.json"
    ))
    .unwrap();
    let changeset = &mut fixture["reply"]["view"]["plan"]["changeset"];
    changeset["fields"] = json!([{
        "module_id": module, "project_id": project, "path": "/limit",
        "old": {"kind": "value", "value": 1}, "old_source": "default",
        "new": {"kind": "value", "value": 7}, "new_source": "project",
        "apply": "live", "reasons": []
    }]);
    let target = &mut changeset["apply_plan"]["project_file_approvals"][0]["target"];
    target["layer"] = json!("project");
    target["module"] = json!(module);
    target["project_id"] = json!(project);
    target.as_object_mut().unwrap().shift_remove("workspace_id");
    decode_plan(&serde_json::to_vec(&fixture["reply"]).unwrap()).unwrap()
}

#[test]
fn settings_reads_dropped_plan_is_discarded_and_stale_base_closes_watch_before_refresh() {
    let (mut driver, mut data) = driver();
    let key = DraftKey::new("a", Level::Project("B".into()));
    let initial = poll(&mut driver, &mut data, Some(&key), None, false);
    take_schema(&mut data, "a".into(), Ok(schema()));
    answer_pair(&mut data, &read_for(&initial, &key), 5);
    stage(&mut data, &key, 7);
    let late = plan(&mut driver, &mut data, &key);
    let other = DraftKey::new("a", Level::User);
    poll(&mut driver, &mut data, Some(&other), None, false);
    let reply = plan_reply();
    let digest = reply.digest.clone();
    take_level_plan(&mut data, &late, review::PlanAnswer::Plan(reply));
    let back = poll(&mut driver, &mut data, Some(&key), None, false);
    assert!(back.contains(&Request::Discard(digest)));
    assert!(
        Driver::level_review(&data)
            .card(&data.settings, Driver::level_reads(&data), &key, HERE)
            .is_none()
    );
    answer_pair(&mut data, &read_for(&back, &key), 5);

    let again = plan(&mut driver, &mut data, &key);
    take_level_plan(&mut data, &again, review::PlanAnswer::BaseChanged);
    let refresh = poll(&mut driver, &mut data, Some(&key), None, false);
    assert!(
        matches!(refresh.as_slice(), [Request::Close, Request::Shows(read)] if read.key() == &key)
    );
    answer_pair(&mut data, &read_for(&refresh, &key), 6);
    // The draft doesn't move onto the newer read by itself: the review
    // that met the change is now the window's comparison of the two,
    // and only the person's Revise draft… moves it.
    let review = Driver::level_review(&data);
    assert_eq!(
        review.available(&data.settings, Driver::level_reads(&data), &key, HERE),
        Err(review::Waiting::Comparing)
    );
    assert_eq!(data.settings.drafts[&key].base_generation(), 5);
    let Some(review::Comparison {
        state: review::CompareState::Fresh(revision),
        ..
    }) = review.comparison(&data.settings, Driver::level_reads(&data), &key, HERE)
    else {
        panic!("the comparison should show the read after the refusal");
    };
    let level = &mut Shown::quiet(&mut data.settings_reads).levels;
    assert!(
        level
            .review
            .revise(&mut data.settings, &level.reads, &revision)
    );
    assert!(
        !poll(&mut driver, &mut data, Some(&key), None, false)
            .iter()
            .any(|request| matches!(request, Request::LevelPlan { .. })),
        "revising sends nothing"
    );
    assert_eq!(
        Driver::level_review(&data).available(
            &data.settings,
            Driver::level_reads(&data),
            &key,
            HERE
        ),
        Ok(())
    );
    assert_eq!(data.settings.drafts[&key].base_generation(), 6);
}

#[test]
fn settings_reads_lost_apply_refreshes_its_hidden_level_after_reconnect_without_resending() {
    let (mut driver, mut data) = driver();
    let key = DraftKey::new("a", Level::Project("B".into()));
    let other = DraftKey::new("a", Level::User);
    let initial = poll(&mut driver, &mut data, Some(&other), None, false);
    take_schema(&mut data, "a".into(), Ok(schema()));
    answer_pair(&mut data, &read_for(&initial, &other), 5);
    stage(&mut data, &other, 8);
    let project = poll(&mut driver, &mut data, Some(&key), None, false);
    answer_pair(&mut data, &read_for(&project, &key), 5);
    stage(&mut data, &key, 7);
    let plan = plan(&mut driver, &mut data, &key);
    take_level_plan(&mut data, &plan, review::PlanAnswer::Plan(plan_reply()));
    // Model the reply to an already authorized send without sending a write.
    let level = &mut Shown::quiet(&mut data.settings_reads).levels;
    let operation = level
        .review
        .card(&data.settings, &level.reads, &key, HERE)
        .unwrap()
        .approve
        .unwrap();
    let apply = level
        .review
        .apply_sent(
            &data.settings,
            &level.reads,
            &operation.plan,
            &operation.operation,
        )
        .unwrap();
    level.applying = Some(apply.clone());
    poll(&mut driver, &mut data, Some(&other), None, false);
    connection_changed(&mut data, &ConnectionState::Dropped);
    let disconnected = poll(&mut driver, &mut data, Some(&other), None, false);
    assert!(
        !disconnected
            .iter()
            .any(|request| matches!(request, Request::Shows(_)))
    );
    assert!(Driver::level_review(&data).locked(&key));

    connection_changed(&mut data, &ConnectionState::Restored { epoch: 1 });
    let refresh = poll(&mut driver, &mut data, Some(&other), None, false);
    let recovered = read_for(&refresh, &key);
    assert!(Driver::level_review(&data).locked(&key));
    take_level_apply(&mut data, &apply, review::ApplyAnswer::Applied);
    assert!(
        data.settings.drafts.contains_key(&key),
        "a reply from the dropped send cannot clear the draft"
    );
    answer_pair(&mut data, &recovered, 6);
    assert!(!Driver::level_review(&data).locked(&key));
    assert_eq!(
        Driver::level_review(&data).notice(&key),
        Some(words::APPLY_NO_REPLY)
    );
    let later = poll(&mut driver, &mut data, Some(&other), None, false);
    assert!(
        !refresh
            .iter()
            .chain(&later)
            .any(|request| matches!(request, Request::LevelApply { .. }))
    );
    assert_eq!(
        data.settings.drafts[&other].held()[0].action,
        EditAction::Set(json!(8))
    );
}

/// An Everywhere plan from `plan-edit.json` made over to module `a`
/// with these rows, under `digest`.
fn everywhere_plan(rows: Value, digest: &str) -> PlanView {
    let mut fixture: Value = serde_json::from_slice(include_bytes!(
        "../../../fixtures/config-settings-v1/plan-edit.json"
    ))
    .unwrap();
    let changeset = &mut fixture["reply"]["view"]["plan"]["changeset"];
    changeset["apply_plan"]["edit_plan"]["write_back"][0]["module_id"] = json!("a");
    changeset["fields"] = rows;
    let mut plan = decode_plan(&serde_json::to_vec(&fixture["reply"]).unwrap()).unwrap();
    plan.digest = digest.into();
    plan
}

/// `/limit` from the default 1 to 8 everywhere, as `project` sees it.
fn limit_row(project: Option<&str>) -> Value {
    json!({
        "module_id": "a", "project_id": project, "path": "/limit",
        "old": {"kind": "value", "value": 1}, "old_source": "default",
        "new": {"kind": "value", "value": 8}, "new_source": "user",
        "apply": "live", "reasons": []
    })
}

fn everywhere_review(driver: &mut Driver, data: &mut Data, key: &DraftKey) -> review::PlanId {
    driver.plan_level(None, data, key, HERE);
    let requests = calls(driver);
    let [Request::LevelPlan { id, .. }] = requests.as_slice() else {
        panic!("expected one plan, got {requests:?}");
    };
    id.clone()
}

fn approval(data: &Data, key: &DraftKey) -> Option<Operation> {
    Driver::level_review(data)
        .card(&data.settings, Driver::level_reads(data), key, HERE)?
        .approve
        .map(|approve| approve.operation)
}

/// On a stamped install an Everywhere edit's plan can name every
/// registered project, so the registry is read once for it even when
/// the level menu never opened. A registered project's row is then
/// checked and approvable; a project the registry doesn't list gets no
/// Approve, its plan is discarded, and no apply goes out. A read that
/// brings another value sets an open plan aside and discards it.
#[test]
fn settings_reads_everywhere_plans_check_projects_against_the_registry() {
    let (mut driver, mut data) = driver();
    take_modules(
        &mut data,
        decode_modules(
            &serde_json::to_vec(&json!({"stamped": true, "modules": [
                {"module_id": "a", "status": "adopted", "gated": true}
            ]}))
            .unwrap(),
        )
        .unwrap(),
    );
    take_schema(&mut data, "a".into(), Ok(schema()));
    let user = DraftKey::new("a", Level::User);
    let initial = poll(&mut driver, &mut data, Some(&user), None, false);
    assert!(
        !initial.contains(&Request::Registry),
        "no edit names a project yet"
    );
    answer_pair(&mut data, &read_for(&initial, &user), 5);
    stage(&mut data, &user, 8);
    let registry_reads = |calls: &[Request]| {
        calls
            .iter()
            .filter(|request| **request == Request::Registry)
            .count()
    };
    assert_eq!(
        registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
        1
    );
    assert_eq!(
        registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
        0,
        "one read is waiting"
    );
    take_registry(
        &mut data,
        Some(
            serde_json::from_value(json!({"projects": [
                {"projectId": "A", "workspaceId": "W", "name": "First"},
                {"projectId": "B", "workspaceId": "W", "name": "Second"}
            ]}))
            .unwrap(),
        ),
    );
    assert_eq!(
        registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
        0
    );

    let registered = everywhere_review(&mut driver, &mut data, &user);
    take_level_plan(
        &mut data,
        &registered,
        review::PlanAnswer::Plan(everywhere_plan(
            json!([limit_row(None), limit_row(Some("B"))]),
            "sha256:registered",
        )),
    );
    assert_eq!(
        approval(&data, &user).map(|operation| operation.target),
        Some("sha256:registered".to_owned())
    );
    Shown::quiet(&mut data.settings_reads).levels.review.close();
    assert!(
        poll(&mut driver, &mut data, Some(&user), None, false)
            .contains(&Request::Discard("sha256:registered".into()))
    );

    let foreign = everywhere_review(&mut driver, &mut data, &user);
    take_level_plan(
        &mut data,
        &foreign,
        review::PlanAnswer::Plan(everywhere_plan(
            json!([limit_row(None), limit_row(Some("Z"))]),
            "sha256:foreign",
        )),
    );
    assert!(approval(&data, &user).is_none());
    assert_eq!(
        Driver::level_review(&data).set_aside(&user),
        Some(words::PLAN_UNVERIFIED)
    );
    let after = poll(&mut driver, &mut data, Some(&user), None, false);
    assert!(after.contains(&Request::Discard("sha256:foreign".into())));
    assert!(
        !after
            .iter()
            .any(|request| matches!(request, Request::LevelApply { .. }))
    );
    assert_eq!(data.settings.drafts[&user].held().len(), 1);

    let admitted = everywhere_review(&mut driver, &mut data, &user);
    take_level_plan(
        &mut data,
        &admitted,
        review::PlanAnswer::Plan(everywhere_plan(json!([limit_row(None)]), "sha256:admitted")),
    );
    assert!(approval(&data, &user).is_some());
    Shown::quiet(&mut data.settings_reads)
        .levels
        .due
        .insert(user.clone());
    let read = read_for(
        &poll(&mut driver, &mut data, Some(&user), None, false),
        &user,
    );
    let mut shown = answer_show(&read, Half::Shown, 5);
    shown.effective = json!({"limit": 3});
    shown.sources = [("/limit".to_owned(), "user".to_owned())].into();
    take_shows(
        &mut data,
        &read,
        Some(shown),
        Some(answer_show(&read, Half::Above, 5)),
    );
    assert!(approval(&data, &user).is_none());
    let after = poll(&mut driver, &mut data, Some(&user), None, false);
    assert!(after.contains(&Request::Discard("sha256:admitted".into())));
    assert_eq!(
        Driver::level_review(&data).set_aside(&user),
        Some(words::PLAN_BASE_CHANGED)
    );
    assert_eq!(
        Driver::level_review(&data).available(
            &data.settings,
            Driver::level_reads(&data),
            &user,
            HERE
        ),
        Ok(())
    );
}

/// A registry read that fails is not asked again on every poll; the next
/// Review of the Everywhere edits asks once more, and only once.
#[test]
fn settings_reads_a_failed_registry_is_asked_again_only_by_the_next_review() {
    let (mut driver, mut data) = driver();
    take_modules(
        &mut data,
        decode_modules(
            &serde_json::to_vec(&json!({"stamped": true, "modules": [
                {"module_id": "a", "status": "adopted", "gated": true}
            ]}))
            .unwrap(),
        )
        .unwrap(),
    );
    take_schema(&mut data, "a".into(), Ok(schema()));
    let user = DraftKey::new("a", Level::User);
    let initial = poll(&mut driver, &mut data, Some(&user), None, false);
    answer_pair(&mut data, &read_for(&initial, &user), 5);
    stage(&mut data, &user, 8);
    let registry_reads = |calls: &[Request]| {
        calls
            .iter()
            .filter(|request| **request == Request::Registry)
            .count()
    };
    assert_eq!(
        registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
        1
    );
    take_registry(&mut data, None);
    for _ in 0..2 {
        assert_eq!(
            registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
            0,
            "a failed read is not asked again by itself"
        );
    }
    everywhere_review(&mut driver, &mut data, &user);
    assert_eq!(
        registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
        1
    );
    assert_eq!(
        registry_reads(&poll(&mut driver, &mut data, Some(&user), None, false)),
        0
    );
}

/// A refused project's notice names the project from the registry. When
/// neither the level picker's read nor the Projects page has named it,
/// the page asks for the registry once, not on every poll, even while
/// the answer still lacks the name.
#[test]
fn settings_reads_ask_the_registry_once_for_an_unnamed_refused_project() {
    let (mut driver, mut data) = driver();
    let demand = |unnamed: bool| {
        Demand::of(vec![WindowDemand {
            window: HERE,
            shown: true,
            key: None,
            opened_from: None,
            key_row: None,
            level_menu: false,
            looks_only: false,
            model_offers: None,
            model_names: Vec::new(),
            unnamed_projects: unnamed,
            searched: Vec::new(),
            searching: false,
            checking: false,
            budgets: false,
            budgets_key: None,
            level_key: None,
            account_order: None,
        }])
    };
    let registry_reads = |calls: &[Request]| {
        calls
            .iter()
            .filter(|request| **request == Request::Registry)
            .count()
    };
    driver.poll(None, &mut data, demand(false));
    assert_eq!(registry_reads(&calls(&mut driver)), 0);
    driver.poll(None, &mut data, demand(true));
    assert_eq!(registry_reads(&calls(&mut driver)), 1);
    driver.poll(None, &mut data, demand(true));
    assert_eq!(
        registry_reads(&calls(&mut driver)),
        0,
        "one read is waiting"
    );
    take_registry(
        &mut data,
        Some(
            serde_json::from_value(json!({"projects": [
                {"projectId": "other", "workspaceId": "W", "name": "Other"}
            ]}))
            .unwrap(),
        ),
    );
    for _ in 0..3 {
        driver.poll(None, &mut data, demand(true));
        assert_eq!(registry_reads(&calls(&mut driver)), 0, "read once");
    }
}

/// A request only the person may cause is allowed for each window on
/// its own before the windows' needs are put together. A window that
/// only looks, beside an idle window that may ask, causes none; the
/// window that may ask causes its own whatever the other does; and once
/// it closes, its demand goes with it. A plan given back is sent for
/// the window whose review it was, unless that window only looks.
#[test]
fn settings_reads_protected_requests_follow_each_windows_own_permission() {
    let window = |number: u64, looks_only: bool, picker: bool| WindowDemand {
        window: review::Owner(number),
        looks_only,
        shown: true,
        key: Some(DraftKey::new("a", Level::User)),
        opened_from: None,
        key_row: None,
        level_menu: false,
        model_offers: picker.then_some((number, ModelSource::Runners)),
        model_names: if picker {
            vec![format!("named/{number}")]
        } else {
            Vec::new()
        },
        unnamed_projects: false,
        searched: Vec::new(),
        searching: false,
        checking: false,
        budgets: false,
        budgets_key: None,
        level_key: None,
        account_order: None,
    };
    let looking = Demand::of(vec![window(1, false, false), window(2, true, true)]);
    assert!(
        looking.model_offers().is_empty() && looking.model_names().is_empty(),
        "the window that only looks asks nothing"
    );
    let asking = Demand::of(vec![window(1, false, true), window(2, true, false)]);
    assert_eq!(
        asking.model_offers(),
        BTreeMap::from([(1, &ModelSource::Runners)]),
        "the trusted window's own model choice reads"
    );
    assert_eq!(asking.model_names(), ["named/1"]);
    assert!(
        !asking.model_catalog(),
        "a model choice never asks for the catalog"
    );
    let closed = Demand::of(vec![window(2, true, true)]);
    assert!(closed.model_offers().is_empty(), "its demand went with it");
    assert!(looking.trusted(review::Owner(1)));
    assert!(!looking.trusted(review::Owner(2)));
    assert!(
        closed.trusted(review::Owner(1)),
        "a closed owner's plan still goes back"
    );
}

/// One window's search, with what it asks to have read.
fn searching(number: u64, looks_only: bool, searched: Vec<DraftKey>) -> WindowDemand {
    WindowDemand {
        window: review::Owner(number),
        looks_only,
        shown: true,
        key: None,
        opened_from: None,
        key_row: None,
        level_menu: false,
        model_offers: None,
        model_names: Vec::new(),
        unnamed_projects: false,
        searched,
        searching: true,
        checking: false,
        budgets: false,
        budgets_key: None,
        level_key: None,
        account_order: None,
    }
}

/// A search asks for the model catalog only for a window that may make
/// protected requests: a looks-only window's search, beside an idle
/// window that may ask, causes none, and the demand ends with the
/// search.
#[test]
fn settings_reads_a_search_asks_for_the_catalog_only_for_a_window_that_may_ask() {
    let idle = |number: u64| WindowDemand {
        searching: false,
        ..searching(number, false, Vec::new())
    };
    assert!(
        !Demand::of(vec![idle(1), searching(2, true, Vec::new())]).model_catalog(),
        "the window that only looks asks nothing through the trusted one"
    );
    assert!(Demand::of(vec![searching(1, false, Vec::new())]).model_catalog());
    assert!(!Demand::of(vec![idle(1)]).model_catalog());
}

/// Check a task names models from the model catalog Settings reads:
/// a window showing it asks for the catalog, unless it only looks.
#[test]
fn settings_reads_check_a_task_asks_for_the_catalog_only_for_a_window_that_may_ask() {
    let checking = |number: u64, looks_only: bool| WindowDemand {
        searching: false,
        checking: true,
        ..searching(number, looks_only, Vec::new())
    };
    assert!(Demand::of(vec![checking(1, false)]).model_catalog());
    assert!(!Demand::of(vec![checking(1, true)]).model_catalog());
}

/// Each module a search asks for is read once while some window
/// searches, however the typed words change what it asks for; a read
/// that failed isn't asked again until the searches end; a module whose
/// settings at that scope are held isn't read at all.
#[test]
fn settings_reads_a_search_reads_each_module_it_asks_for_once() {
    let (mut driver, mut data) = driver();
    let wanted = DraftKey::new("a", Level::User);
    let reads = |driver: &mut Driver, data: &mut Data, demand: Demand| {
        driver.poll(None, data, demand);
        calls(driver)
            .into_iter()
            .filter_map(|call| match call {
                Request::Shows(read) => Some(read),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let search = |keys: Vec<DraftKey>| Demand::of(vec![searching(1, false, keys)]);
    let sent = reads(&mut driver, &mut data, search(vec![wanted.clone()]));
    assert_eq!(
        sent.iter().map(levels::Read::key).collect::<Vec<_>>(),
        [&wanted]
    );
    take_shows(&mut data, &sent[0], None, None);
    for keys in [vec![], vec![wanted.clone()], vec![wanted.clone()]] {
        assert!(
            reads(&mut driver, &mut data, search(keys)).is_empty(),
            "neither typing nor a failed read asks again"
        );
    }
    let ended = Demand::of(vec![WindowDemand {
        searching: false,
        ..searching(1, false, Vec::new())
    }]);
    assert!(reads(&mut driver, &mut data, ended).is_empty());
    assert_eq!(
        reads(&mut driver, &mut data, search(vec![wanted.clone()])).len(),
        1,
        "a new search asks once more"
    );
}

fn watches(calls: &[Request]) -> usize {
    calls
        .iter()
        .filter(|request| **request == Request::Watch)
        .count()
}

/// Sign-ins & keys, shown alone, holds the one settings watch open for
/// the vault's sync setting and asks for nothing else Settings reads:
/// its polls ask exactly what an idle poll asks, and the watch. With
/// Settings shown in another window too there is still one watch.
#[test]
fn sign_ins_alone_opens_the_one_watch_and_asks_nothing_else_of_settings() {
    let (mut idle, mut idle_data) = driver();
    let (mut sign_ins, mut data) = driver();
    let mut asked = Vec::new();
    let mut idle_asked = Vec::new();
    for _ in 0..3 {
        idle.poll(None, &mut idle_data, Demand::of(Vec::new()));
        idle_asked.extend(calls(&mut idle));
        sign_ins.poll(
            None,
            &mut data,
            Demand::of(Vec::new()).with_watch_alone(true),
        );
        asked.extend(calls(&mut sign_ins));
    }
    assert_eq!(watches(&idle_asked), 0);
    assert_eq!(watches(&asked), 1, "{asked:?}");
    let others = asked
        .into_iter()
        .filter(|request| *request != Request::Watch)
        .collect::<Vec<_>>();
    assert_eq!(others, idle_asked, "Sign-ins asked Settings for more");

    // Settings shown in a second window shares the one watch.
    let settings = WindowDemand {
        window: HERE,
        shown: true,
        key: None,
        opened_from: None,
        key_row: None,
        level_menu: false,
        looks_only: false,
        model_offers: None,
        model_names: Vec::new(),
        unnamed_projects: false,
        searched: Vec::new(),
        searching: false,
        checking: false,
        budgets: false,
        budgets_key: None,
        level_key: None,
        account_order: None,
    };
    sign_ins.poll(
        None,
        &mut data,
        Demand::of(vec![settings]).with_watch_alone(true),
    );
    assert_eq!(watches(&calls(&mut sign_ins)), 0, "a second watch opened");
}

/// The details of a Fonso that follows Settings ask for the one level that
/// holds for it, once, and again when the module says that it changed.
#[test]
fn details_read_the_level_they_follow_once_and_after_each_change() {
    let (mut driver, mut data) = driver();
    let key = DraftKey::new("prefrontal", Level::Project("P".into()));
    let window = || searching(1, true, Vec::new()).with_level(Some(key.clone()));
    let mut asked = Vec::new();
    let mut poll = |driver: &mut Driver, data: &mut Data| {
        driver.poll(None, data, Demand::of(vec![window()]));
        asked.extend(calls(driver));
        std::mem::take(&mut asked)
    };
    let mut first = Vec::new();
    for _ in 0..3 {
        first.extend(poll(&mut driver, &mut data));
    }
    let shows = |calls: &[Request]| {
        calls
            .iter()
            .filter(|call| matches!(call, Request::Shows(read) if *read.key() == key))
            .count()
    };
    assert_eq!((watches(&first), shows(&first)), (1, 1), "{first:?}");
    answer_pair(&mut data, &read_for(&first, &key), 1);
    assert_eq!(shows(&poll(&mut driver, &mut data)), 0, "it is read");
    take_watch(
        &mut data,
        alfonso_core::wire::settings::decode_watch(
            &serde_json::to_vec(&json!({
                "event": "change", "module_id": "prefrontal", "status": "adopted",
            }))
            .unwrap(),
        )
        .unwrap()
        .unwrap(),
    );
    let mut again = Vec::new();
    for _ in 0..3 {
        again.extend(poll(&mut driver, &mut data));
    }
    assert_eq!(shows(&again), 1, "{again:?}");
}

/// A change to the Credential Vault's settings, and a resync, make its
/// sync setting as last read unproven; another module's change doesn't.
/// So does the watch opening, which may have missed one.
#[test]
fn the_vault_settings_count_moves_on_the_vaults_change_and_on_a_watch_gap() {
    let (mut sign_ins, mut data) = driver();
    let start = vault_settings_seen(&data);
    sign_ins.poll(
        None,
        &mut data,
        Demand::of(Vec::new()).with_watch_alone(true),
    );
    let opened = vault_settings_seen(&data);
    assert!(opened > start, "the watch opening is a gap");
    let change = |module: &str| {
        alfonso_core::wire::settings::decode_watch(
            &serde_json::to_vec(&json!({
                "event": "change", "module_id": module, "status": "adopted",
            }))
            .unwrap(),
        )
        .unwrap()
        .unwrap()
    };
    take_watch(&mut data, change("routing"));
    assert_eq!(vault_settings_seen(&data), opened);
    take_watch(&mut data, change("claustrum"));
    assert!(vault_settings_seen(&data) > opened);
}

/// A later read of the model list that fails leaves the list read before
/// in place; only a first read that fails leaves none.
#[test]
fn a_failed_read_keeps_the_model_list_read_before() {
    let (_, mut data) = driver();
    take_models(&mut data, Err(()));
    assert!(matches!(data.settings_reads.models, Some(Err(()))));
    let list = |id: &str| {
        Ok(vec![ModelEntry {
            id: id.into(),
            name: None,
            provider: "Example".into(),
            retired: false,
        }])
    };
    take_models(&mut data, list("example/one"));
    take_models(&mut data, Err(()));
    assert_eq!(data.settings_reads.models, Some(list("example/one")));
    take_models(&mut data, list("example/two"));
    assert_eq!(data.settings_reads.models, Some(list("example/two")));
}
