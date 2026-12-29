//! What a change made in a settings file outside the app reads as, which
//! writes its review offers, and how Subconscious's answers move it: read
//! from Subconscious's pinned samples where they cover it.

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::wire::settings::{decode_modules, decode_plan, decode_schema};

fn sample(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/config-settings-v1")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

fn plan_of(view: &Value) -> PlanView {
    decode_plan(
        json!({"op": "config.plan_get", "view": view})
            .to_string()
            .as_bytes(),
    )
    .unwrap()
}

/// The pinned card's plan view: one user file of the module `demo`.
fn card_view() -> Value {
    sample("settings-card-open.json")["plan_get_view"].clone()
}

fn project_recording(recording: &[u8]) -> Value {
    serde_json::from_slice::<Value>(recording).unwrap()["reply"].clone()
}

fn project_status() -> Vec<WaitingProjectFile> {
    let reply = project_recording(include_bytes!(
        "../../../../../fixtures/config-project-files-v1-pretag/status-hand-edited.json"
    ));
    crate::wire::settings::file_change::decode_status(reply.to_string().as_bytes())
        .unwrap()
        .waiting_project_files
}

fn mixed_capture() -> Value {
    project_recording(include_bytes!(
        "../../../../../fixtures/config-project-files-v1-pretag/pending-proposal.json"
    ))["view"]
        .clone()
}

#[test]
fn project_file_review_buttons_require_status_for_the_matching_module_and_project() {
    let state = SettingsState::default();
    let files = project_status();
    let name = |_: &str| Some("Atlas Web".into());
    let level = Level::Project("project-one".into());
    assert!(project_note(&state, &[], "a", &level, &name).is_none());
    assert!(project_note(&state, &files, "other", &level, &name).is_none());
    assert!(project_note(&state, &files, "a", &Level::Project("other".into()), &name).is_none());
    let note = project_note(&state, &files, "a", &level, &name).unwrap();
    assert_eq!(note.body, PROJECT_REVIEW_BODY);
    assert!(note.review);
    let everywhere = project_note(&state, &files, "a", &Level::User, &name).unwrap();
    assert!(everywhere.title.contains("Atlas Web"));
    assert_eq!(everywhere.body, OF_PROJECTS_REVIEW_BODY);
    assert!(everywhere.review);
}

#[test]
fn project_file_review_cannot_write_if_a_recorded_file_cannot_be_shown() {
    let mut waiting = waiting(card_view());
    let mut plan = mixed_capture();
    plan["plan"]["changeset"]["apply_plan"]["project_file_approvals"][0]["target"]
        .as_object_mut()
        .unwrap()
        .remove("relative_path");
    waiting.recheck();
    let status = waiting.begin_read().unwrap();
    assert!(waiting.take_project_files(status, project_status()));
    let card = waiting.approval().unwrap().digest.clone();
    assert!(waiting.open_capture());
    let capture = waiting.begin_capture().unwrap();
    assert!(waiting.begin_capture().is_none());
    assert!(waiting.capture_answered(capture, Read::Plan(Box::new(plan_of(&plan)))));
    let (state, names) = drawn_state();
    let view = waiting
        .review(&state, &names, &|_| Some("Atlas Web".into()))
        .unwrap();
    assert_eq!(view.notice.as_deref(), Some(INCOMPLETE_CAPTURE));
    assert!(view.approve.is_none() && view.undo.is_none());
    assert!(waiting.operation(Act::Approve).is_none() && waiting.operation(Act::Undo).is_none());
    assert_eq!(waiting.approval().unwrap().digest, card);
}

fn field(module: &str, path: &str, old: Value, new: Value, apply: &str) -> Value {
    json!({
        "apply": apply, "module_id": module, "path": path, "project_id": null,
        "old": {"kind": "value", "value": old}, "new": {"kind": "value", "value": new},
        "old_source": "user", "new_source": "user", "reasons": []
    })
}

fn file(module: &str, path: &str) -> Value {
    json!({"affected_projects": [], "layer": "user", "module_id": module, "path": path, "workspace_id": null})
}

/// Two settings of Magic Context's file and one of the Model Catalog's
/// change together; the second applies after it restarts.
fn drawn_view() -> Value {
    let mut view = card_view();
    view["plan"]["changeset"]["fields"] = json!([
        field(
            "magic-context",
            "/clock_note",
            json!("30m"),
            json!("1h"),
            "live"
        ),
        field(
            "magic-context",
            "/rerank/top_n",
            json!(20),
            json!(10),
            "live"
        ),
        field(
            "fusiform",
            "/catalog/store_url",
            json!("https://models.cortexkit.io"),
            json!("https://models.example.org"),
            "module_restart"
        ),
    ]);
    view["settings_file_change"]["files"] = json!([
        file(
            "magic-context",
            "/home/example/cortexkit/magic-context.jsonc"
        ),
        file("fusiform", "/home/example/cortexkit/fusiform.jsonc"),
    ]);
    view
}

fn drawn_state() -> (SettingsState, ModuleNames) {
    let mut state = SettingsState::default();
    let schema = |id: &str, properties: Value| {
        decode_schema(
            json!({"module_id": id, "schema_digest": "test",
                "schema": {"type": "object", "properties": properties}})
            .to_string()
            .as_bytes(),
        )
        .unwrap()
    };
    state.schemas.insert(
        "magic-context".into(),
        Ok(schema(
            "magic-context",
            json!({
                "clock_note": {"type": "string", "title": "Clock note interval"},
                "rerank": {"type": "object", "title": "Search reranking", "properties": {
                    "top_n": {"type": "integer", "title": "Reranking candidate count"}}}
            }),
        )),
    );
    state.schemas.insert(
        "fusiform".into(),
        Ok(schema(
            "fusiform",
            json!({"catalog": {"type": "object", "title": "Catalog", "properties": {
                "store_url": {"type": "string", "title": "Store URL"}}}}),
        )),
    );
    state.modules = Some(Ok(decode_modules(
        json!({"stamped": true, "modules": [
            {"module_id": "magic-context", "display_name": "Context and Memory Manager", "status": "pending_proposal", "gated": true},
            {"module_id": "fusiform", "display_name": "Model Catalog", "status": "pending_proposal", "gated": true}
        ]})
        .to_string()
        .as_bytes(),
    )
    .unwrap()));
    (state, ModuleNames::default())
}

/// A change read in full, as a status read and its plan's read give it.
fn waiting(view: Value) -> Waiting {
    let mut waiting = Waiting::default();
    waiting.recheck();
    let serial = waiting.begin_read().unwrap();
    assert!(waiting.read_answered(serial, Read::Plan(Box::new(plan_of(&view)))));
    waiting
}

fn refusal(code: &str, message: &str, detail: Option<Value>) -> CallError {
    CallError::Module(ErrorBody {
        code: code.into(),
        message: message.into(),
        detail,
    })
}

#[test]
fn the_pinned_card_reads_as_one_change_in_one_file() {
    let waiting = waiting(card_view());
    let digest = card_view()["digest"].as_str().unwrap().to_owned();
    assert_eq!(
        waiting.approval().cloned(),
        Some(ApprovalRow {
            digest,
            question: "A setting was changed outside Alfonso".into(),
            about: "It doesn\u{2019}t count until you approve it.",
            agent: None,
        })
    );
    assert_eq!(waiting.modules(), BTreeSet::from(["demo".to_owned()]));
}

#[test]
fn the_review_lists_every_change_in_every_module_as_drawn() {
    let (state, names) = drawn_state();
    let mut waiting = waiting(drawn_view());
    assert_eq!(
        waiting.approval().unwrap().question,
        "3 settings were changed outside Alfonso"
    );
    waiting.open_review();
    let view = waiting.review(&state, &names, &|_| None).unwrap();
    assert_eq!(view.title, "3 settings were changed outside Alfonso");
    assert_eq!(
        view.about,
        Some("They don\u{2019}t count until you approve them.")
    );
    assert!(view.reasons.is_empty() && view.came_in.is_none());
    assert_eq!((view.agent.as_ref(), view.told.as_ref()), (None, None));
    let groups: Vec<_> = view
        .groups
        .iter()
        .map(|group| (group.name.as_str(), group.files.as_str()))
        .collect();
    assert_eq!(
        groups,
        [
            ("Context and Memory Manager", "magic-context.jsonc"),
            ("Model Catalog", "fusiform.jsonc"),
        ]
    );
    let rows: Vec<_> = view
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| {
            (
                row.label.as_str(),
                row.path.as_str(),
                row.old.as_str(),
                row.new.as_str(),
                row.takes_effect.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        rows,
        [
            ("Clock note interval", "/clock_note", "30m", "1h", None),
            (
                "Reranking candidate count",
                "/rerank/top_n",
                "20",
                "10",
                None
            ),
            (
                "Store URL",
                "/catalog/store_url",
                "https://models.cortexkit.io",
                "https://models.example.org",
                Some("Applies after Model Catalog restarts")
            ),
        ]
    );
    assert_eq!(
        view.undo.as_ref().map(|button| button.label),
        Some("Undo the changes")
    );
    assert_eq!(
        view.approve.as_ref().map(|button| button.label),
        Some("Approve")
    );
    assert!(view.failures.is_empty() && !view.review_again);
}

#[test]
fn a_workspace_file_is_one_setting_marked_where_its_projects_read_it() {
    let projection = sample("workspace-settings-card.json")["view_projection"].clone();
    let mut view = card_view();
    view["plan"]["changeset"]["fields"] = projection["plan"]["changeset"]["fields"].clone();
    view["settings_file_change"] = projection["settings_file_change"].clone();
    let mut waiting = waiting(view);
    waiting.open_review();
    let review = waiting
        .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
            None
        })
        .unwrap();
    assert_eq!(review.title, "A setting was changed outside Alfonso");
    assert_eq!(review.groups[0].rows.len(), 1);
    // It isn't for one project alone, so no project is named.
    assert_eq!(review.groups[0].rows[0].place, None);
    let says = "A change to 6 waits for approval.";
    let marked = |level| waiting.marks("a", &level).into_iter().collect::<Vec<_>>();
    assert_eq!(
        marked(Level::Workspace("W".into())),
        [("/limit".to_owned(), says.to_owned())]
    );
    assert_eq!(
        marked(Level::Project("first".into())),
        [("/limit".to_owned(), says.to_owned())]
    );
    assert!(marked(Level::User).is_empty());
    assert!(marked(Level::Workspace("other".into())).is_empty());
}

#[test]
fn the_page_marks_each_setting_the_file_changed() {
    let waiting = waiting(drawn_view());
    assert_eq!(
        waiting.marks("magic-context", &Level::User),
        BTreeMap::from([
            (
                "/clock_note".to_owned(),
                "A change to 1h waits for approval.".to_owned()
            ),
            (
                "/rerank/top_n".to_owned(),
                "A change to 10 waits for approval.".to_owned()
            ),
        ])
    );
    let banner = waiting
        .banner("magic-context", "Context and Memory Manager")
        .unwrap();
    assert_eq!(
        banner.title,
        "A change made outside Alfonso waits for approval"
    );
    assert_eq!(
        banner.body,
        "Context and Memory Manager keeps the settings shown here until the change is approved, \
         here or on your phone."
    );
    assert!(waiting.banner("aft", "AFT").is_none());
}

#[test]
fn a_plan_made_in_settings_is_not_a_change_in_the_files() {
    let mut waiting = Waiting::default();
    waiting.recheck();
    let serial = waiting.begin_read().unwrap();
    let edit = plan_of(&sample("plan-edit.json")["reply"]["view"]);
    waiting.read_answered(serial, Read::Plan(Box::new(edit)));
    assert_eq!(waiting.approval(), None);
}

#[test]
fn the_watch_reads_again_when_a_rows_waiting_change_comes_moves_or_clears() {
    let rows = |pending: Option<&str>| {
        let mut row = json!({"module_id": "demo", "status": "adopted", "gated": true});
        if let Some(digest) = pending {
            row["status"] = json!("pending_proposal");
            row["pending_plan"] = json!(digest);
        }
        decode_modules(
            json!({"stamped": true, "modules": [row]})
                .to_string()
                .as_bytes(),
        )
        .unwrap()
        .modules
    };
    let mut waiting = Waiting::default();
    let due = |waiting: &mut Waiting, rows: &[ModuleRow], resync| {
        let moved = waiting.take_rows(rows, resync);
        let read = waiting.begin_read();
        if let Some(serial) = read {
            waiting.read_answered(serial, Read::Nothing);
        }
        (moved, read.is_some())
    };
    assert_eq!(due(&mut waiting, &rows(None), true), (true, true));
    assert_eq!(due(&mut waiting, &rows(None), false), (false, false));
    // Older services could leave the last digest on an already adopted row.
    let mut stale = rows(Some("sha256:1"));
    stale[0].status = Status::Adopted;
    assert_eq!(due(&mut waiting, &stale, false), (false, false));
    assert_eq!(
        due(&mut waiting, &rows(Some("sha256:1")), false),
        (true, true)
    );
    assert_eq!(
        due(&mut waiting, &rows(Some("sha256:1")), false),
        (false, false)
    );
    assert_eq!(
        due(&mut waiting, &rows(Some("sha256:2")), false),
        (true, true)
    );
    assert_eq!(due(&mut waiting, &rows(None), false), (true, true));
}

#[test]
fn a_read_answers_only_the_read_under_way() {
    let mut waiting = Waiting::default();
    waiting.recheck();
    let first = waiting.begin_read().unwrap();
    waiting.recheck();
    assert_eq!(waiting.begin_read(), None, "one read at a time");
    assert!(!waiting.read_answered(first + 1, Read::Nothing));
    assert!(waiting.read_answered(first, Read::Plan(Box::new(plan_of(&card_view())))));
    let second = waiting.begin_read().unwrap();
    // A failed read keeps the change the person can see.
    waiting.read_answered(second, Read::Failed("no link".into()));
    assert!(waiting.approval().is_some());
}

#[test]
fn approve_and_undo_authorize_exactly_the_reviewed_plan_once() {
    let digest = card_view()["digest"].as_str().unwrap().to_owned();
    let mut waiting = waiting(card_view());
    assert_eq!(
        waiting.operation(Act::Approve),
        None,
        "nothing before the review opens"
    );
    waiting.open_review();
    let approve = waiting.operation(Act::Approve).unwrap();
    assert_eq!(
        approve,
        Operation {
            kind: "config.apply",
            target: digest.clone(),
            choice: "Approve".into()
        }
    );
    let undo = waiting.operation(Act::Undo).unwrap();
    assert_eq!(
        undo,
        Operation {
            kind: "config.revert",
            target: digest.clone(),
            choice: "Undo the change".into()
        }
    );
    // An operation the review didn't offer sends nothing.
    assert_eq!(waiting.send(Act::Approve, &undo), None);
    let sent = waiting.send(Act::Approve, &approve).unwrap();
    assert_eq!(
        sent,
        Request {
            act: Act::Approve,
            digest: digest.clone()
        }
    );
    // While the computer's check waits, no press sends anything else.
    assert_eq!(waiting.operation(Act::Approve), None);
    assert_eq!(waiting.operation(Act::Undo), None);
    assert_eq!(waiting.send(Act::Approve, &approve), None);
    let view = waiting
        .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
            None
        })
        .unwrap();
    assert_eq!(view.waiting, Some(CHECKING));
    assert!(view.approve.unwrap().operation.is_none());
    assert!(view.undo.unwrap().operation.is_none());
    // A refusal leaves the review open, and the person's retry is the same
    // request for the same plan.
    assert!(!waiting.answered(
        &sent,
        Answer::Refused("The computer's check was cancelled.".into())
    ));
    let view = waiting
        .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
            None
        })
        .unwrap();
    assert_eq!(view.failures, ["The computer's check was cancelled."]);
    assert_eq!(waiting.send(Act::Approve, &approve), Some(sent.clone()));
    assert!(waiting.answered(&sent, Answer::Done));
    assert!(!waiting.review_open());
    assert_eq!(waiting.approval(), None);
    assert!(waiting.reading(), "a done write reads the status again");
}

#[test]
fn a_withdrawn_change_is_not_an_approval_and_neither_old_action_can_be_sent() {
    for act in [Act::Approve, Act::Undo] {
        let mut waiting = waiting(card_view());
        waiting.open_review();
        let old = waiting.operation(act).unwrap();
        assert!(waiting.recheck());
        let serial = waiting.begin_read().unwrap();
        assert!(waiting.read_answered(serial, Read::Nothing));
        assert!(waiting.approval().is_none());
        assert_eq!(waiting.send(act, &old), None, "the capture was withdrawn");
        assert!(waiting.sending().is_none());
        let view = waiting
            .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
                None
            })
            .unwrap();
        assert_eq!(view.notice.as_deref(), Some(gone_words()));
        assert!(view.approve.is_none() && view.undo.is_none());
    }
}

#[test]
fn a_new_capture_requires_review_before_it_can_replace_the_old_one() {
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let old = waiting.operation(Act::Approve).unwrap();
    let mut next = plan_of(&drawn_view());
    next.digest = "sha256:new-file-change".into();
    assert!(waiting.recheck());
    let serial = waiting.begin_read().unwrap();
    assert!(waiting.read_answered(serial, Read::Plan(Box::new(next.clone()))));
    assert_eq!(waiting.send(Act::Approve, &old), None);
    assert!(waiting.operation(Act::Undo).is_none());
    let (state, names) = drawn_state();
    let view = waiting.review(&state, &names, &|_| None).unwrap();
    assert!(view.review_again && view.approve.is_none() && view.undo.is_none());
    assert!(waiting.review_again());
    let fresh = waiting.operation(Act::Approve).unwrap();
    assert_eq!(fresh.target, next.digest);
    assert_eq!(waiting.send(Act::Approve, &old), None);
    assert_eq!(
        waiting.send(Act::Approve, &fresh).unwrap().digest,
        next.digest
    );
}

#[test]
fn a_late_answer_only_settles_the_capture_it_was_sent_for() {
    for answer in [
        Answer::Done,
        Answer::Gone,
        Answer::Refused("cancelled".into()),
        Answer::Lost,
    ] {
        let mut waiting = waiting(card_view());
        waiting.open_review();
        let old = waiting.operation(Act::Approve).unwrap();
        let sent = waiting.send(Act::Approve, &old).unwrap();
        let mut next = plan_of(&drawn_view());
        next.digest = "sha256:new-file-change".into();
        waiting.recheck();
        let serial = waiting.begin_read().unwrap();
        waiting.read_answered(serial, Read::Plan(Box::new(next.clone())));
        assert_eq!(waiting.sending(), Some(&sent));
        assert!(waiting.operation(Act::Undo).is_none());
        let lost = matches!(answer, Answer::Lost);
        waiting.answered(&sent, answer);
        assert_eq!(waiting.approval().unwrap().digest, next.digest);
        if lost {
            let serial = waiting.begin_read().unwrap();
            waiting.read_answered(serial, Read::Plan(Box::new(next.clone())));
        }
        assert_eq!(waiting.send(Act::Approve, &old), None);
        assert!(waiting.operation(Act::Approve).is_none());
        assert!(waiting.operation(Act::Undo).is_none());
        waiting.close_review();
        waiting.open_review();
        assert_eq!(waiting.operation(Act::Approve).unwrap().target, next.digest);
    }
}

#[test]
fn closing_and_opening_a_different_capture_does_not_transfer_a_late_answer() {
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let old = waiting.operation(Act::Undo).unwrap();
    let sent = waiting.send(Act::Undo, &old).unwrap();
    assert!(waiting.close_review());
    let mut next = plan_of(&drawn_view());
    next.digest = "sha256:new-file-change".into();
    waiting.recheck();
    let serial = waiting.begin_read().unwrap();
    waiting.read_answered(serial, Read::Plan(Box::new(next.clone())));
    waiting.open_review();
    assert!(waiting.operation(Act::Approve).is_none());
    assert!(!waiting.answered(&sent, Answer::Done));
    assert!(waiting.review_open());
    assert_eq!(waiting.operation(Act::Approve).unwrap().target, next.digest);
    assert_eq!(waiting.send(Act::Undo, &old), None);
}

#[test]
fn a_withdrawal_is_not_reversed_by_a_late_read_started_before_the_answer() {
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let old = waiting.operation(Act::Approve).unwrap();
    let sent = waiting.send(Act::Approve, &old).unwrap();
    waiting.recheck();
    let before = waiting.begin_read().unwrap();
    waiting.answered(&sent, Answer::Gone);
    waiting.read_answered(before, Read::Plan(Box::new(plan_of(&card_view()))));
    assert!(waiting.approval().is_none());
    let after = waiting.begin_read().unwrap();
    waiting.read_answered(after, Read::Nothing);
    assert!(waiting.approval().is_none());
}

#[test]
fn files_changed_again_stop_both_writes_until_the_person_reviews_again() {
    let (state, names) = drawn_state();
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let sent = waiting
        .send(Act::Approve, &waiting.operation(Act::Approve).unwrap())
        .unwrap();
    waiting.answered(&sent, Answer::Changed);
    let view = waiting.review(&state, &names, &|_| None).unwrap();
    assert_eq!(view.failures, [CHANGED_AGAIN]);
    assert!(view.review_again && view.approve.is_none() && view.undo.is_none());
    assert_eq!(waiting.operation(Act::Approve), None);
    assert_eq!(waiting.operation(Act::Undo), None);
    // Reviewing again waits for the read the refusal started, then shows the
    // new change.
    waiting.review_again();
    assert_eq!(
        waiting
            .review(&state, &names, &|_| None)
            .unwrap()
            .notice
            .as_deref(),
        Some(READING)
    );
    let serial = waiting.begin_read().unwrap();
    waiting.read_answered(serial, Read::Plan(Box::new(plan_of(&drawn_view()))));
    let view = waiting.review(&state, &names, &|_| None).unwrap();
    assert_eq!(view.groups.len(), 2);
    assert_eq!(
        waiting.operation(Act::Approve).unwrap().target,
        plan_of(&drawn_view()).digest
    );
}

#[test]
fn a_withdrawn_card_needs_a_later_file_read_even_across_a_failed_check() {
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let view = |w: &Waiting| {
        w.review(&SettingsState::default(), &ModuleNames::default(), &|_| {
            None
        })
        .unwrap()
    };
    let opening = view(&waiting).list;
    let approve = waiting.operation(Act::Approve).unwrap();
    waiting.recheck();
    let old = waiting.begin_read().unwrap();
    waiting.delivery_changed();
    let fresh = waiting.begin_read().unwrap();
    assert!(!waiting.read_answered(old, Read::Nothing));
    assert!(waiting.read_answered(fresh, Read::Failed("No connection".into())));
    assert!(waiting.approval().is_some());
    assert!(view(&waiting).review_again);
    assert_eq!(waiting.send(Act::Approve, &approve), None);
    assert_eq!(waiting.operation(Act::Undo), None);
    assert!(waiting.review_again());
    waiting.recheck();
    let retry = waiting.begin_read().unwrap();
    assert!(waiting.read_answered(retry, Read::Plan(Box::new(plan_of(&card_view())))));
    assert_ne!(view(&waiting).list, opening);
    assert_eq!(waiting.operation(Act::Approve), Some(approve));
    assert!(waiting.operation(Act::Undo).is_some());
}

#[test]
fn the_same_digest_on_a_different_base_cannot_take_a_press_from_a_file_review() {
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let approve = waiting.operation(Act::Approve).unwrap();
    let mut replacement = plan_of(&card_view());
    replacement.base_revision += 1;
    waiting.recheck();
    let serial = waiting.begin_read().unwrap();
    assert!(waiting.read_answered(serial, Read::Plan(Box::new(replacement))));
    assert!(!waiting.reviewing_change());
    assert_eq!(waiting.send(Act::Approve, &approve), None);
    assert_eq!(waiting.operation(Act::Undo), None);
    assert!(waiting.review_again());
    assert!(waiting.operation(Act::Approve).is_some());
}

#[test]
fn a_failed_check_after_a_lost_reply_never_reactivates_the_old_buttons() {
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let approve = waiting.operation(Act::Approve).unwrap();
    let sent = waiting.send(Act::Approve, &approve).unwrap();
    waiting.answered(&sent, Answer::Lost);
    let serial = waiting.begin_read().unwrap();
    assert!(waiting.read_answered(serial, Read::Failed("No connection".into())));
    for _ in 0..2 {
        assert_eq!(waiting.send(Act::Approve, &approve), None);
        assert_eq!(waiting.operation(Act::Undo), None);
        let view = waiting
            .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
                None
            })
            .unwrap();
        assert!(view.review_again && view.approve.is_none() && view.undo.is_none());
        assert!(waiting.close_review());
        waiting.open_review();
    }
    assert!(waiting.review_again());
    waiting.recheck();
    let serial = waiting.begin_read().unwrap();
    waiting.read_answered(serial, Read::Plan(Box::new(plan_of(&card_view()))));
    assert_eq!(waiting.send(Act::Approve, &approve), Some(sent));
}

#[test]
fn a_lost_reply_locks_the_writes_until_a_later_read_answers() {
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let undo = waiting.operation(Act::Undo).unwrap();
    let sent = waiting.send(Act::Undo, &undo).unwrap();
    waiting.answered(&sent, Answer::Lost);
    assert_eq!(waiting.operation(Act::Undo), None);
    // A second answer to the same request is too late to count.
    assert!(!waiting.answered(&sent, Answer::Done));
    let serial = waiting.begin_read().unwrap();
    waiting.read_answered(serial, Read::Plan(Box::new(plan_of(&card_view()))));
    assert_eq!(waiting.operation(Act::Undo), Some(undo));
}

#[test]
fn a_lost_reply_whose_write_was_done_says_nothing_waits() {
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let sent = waiting
        .send(Act::Approve, &waiting.operation(Act::Approve).unwrap())
        .unwrap();
    waiting.answered(&sent, Answer::Lost);
    let serial = waiting.begin_read().unwrap();
    waiting.read_answered(serial, Read::Nothing);
    let view = waiting
        .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
            None
        })
        .unwrap();
    assert_eq!(view.notice.as_deref(), Some(gone_words()));
    assert!(view.approve.is_none() && view.undo.is_none());
    assert_eq!(waiting.approval(), None);
}

#[test]
fn undo_says_each_refused_files_own_reason() {
    let changed = sample("revert-changed.json")["reply"].clone();
    let answer = revert_answer(Err(&refusal(
        changed["code"].as_str().unwrap(),
        changed["message"].as_str().unwrap(),
        Some(changed["detail"].clone()),
    )));
    let mut waiting = waiting(card_view());
    waiting.open_review();
    let sent = waiting
        .send(Act::Undo, &waiting.operation(Act::Undo).unwrap())
        .unwrap();
    waiting.answered(&sent, answer);
    let view = waiting
        .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
            None
        })
        .unwrap();
    assert_eq!(
        view.failures,
        ["demo.jsonc: the user file changed since planning"]
    );
    assert!(view.review_again);
}

#[test]
fn answers_read_as_subconscious_words_them() {
    let unknown = sample("revert-unknown.json")["reply"].clone();
    assert_eq!(
        revert_answer(Err(&refusal(
            unknown["code"].as_str().unwrap(),
            unknown["message"].as_str().unwrap(),
            Some(unknown["detail"].clone()),
        ))),
        Answer::Gone
    );
    assert_eq!(revert_answer(Ok(())), Answer::Done);
    let changed = sample("apply-changed.json")["reply"].clone();
    assert_eq!(
        apply_answer(Err(&refusal(
            changed["code"].as_str().unwrap(),
            changed["message"].as_str().unwrap(),
            None,
        ))),
        Answer::Changed
    );
    assert_eq!(
        apply_answer(Err(&refusal("plan_unknown", "gone", None))),
        Answer::Gone
    );
    let replaced = refusal("plan_stale", "replaced", None);
    assert_eq!(apply_answer(Err(&replaced)), Answer::Gone);
    assert_eq!(revert_answer(Err(&replaced)), Answer::Gone);
    assert_eq!(
        apply_answer(Err(&refusal("approval_surface_unavailable", "none", None))),
        Answer::Refused(
            refusal_sentence("approval_surface_unavailable")
                .unwrap()
                .to_owned()
        )
    );
    assert_eq!(apply_answer(Ok(())), Answer::Done);
}

/// An answer that came but couldn't be read reaches the app as `NotSent`.
/// The change may have been approved or undone, so it is lost, not refused.
#[test]
fn a_write_with_no_proof_that_it_stayed_here_is_lost_not_refused() {
    let unproven = || CallError::NotSent("the answer couldn't be read".into());
    assert_eq!(apply_answer(Err(&unproven())), Answer::Lost);
    assert_eq!(revert_answer(Err(&unproven())), Answer::Lost);
    let never = crate::wire::no_link();
    assert!(matches!(apply_answer(Err(&never)), Answer::Refused(_)));
    assert!(matches!(revert_answer(Err(&never)), Answer::Refused(_)));
}

#[test]
fn a_change_whose_timing_the_app_cant_say_is_only_undone_here() {
    let mut view = card_view();
    view["plan"]["changeset"]["fields"][0]["apply"] = json!("some_future_class");
    let mut waiting = waiting(view);
    waiting.open_review();
    let review = waiting
        .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
            None
        })
        .unwrap();
    assert!(review.approve.is_none());
    assert_eq!(review.untold, Some(UNTOLD));
    assert!(review.undo.unwrap().operation.is_some());
    assert_eq!(waiting.operation(Act::Approve), None);
}

#[test]
fn a_review_opened_before_any_read_reads_first() {
    let mut waiting = Waiting::default();
    waiting.open_review();
    assert_eq!(
        waiting
            .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
                None
            },)
            .unwrap()
            .notice
            .as_deref(),
        Some(READING)
    );
    let serial = waiting.begin_read().unwrap();
    waiting.read_answered(serial, Read::Nothing);
    assert_eq!(
        waiting
            .review(&SettingsState::default(), &ModuleNames::default(), &|_| {
                None
            },)
            .unwrap()
            .notice
            .as_deref(),
        Some(gone_words())
    );
}

fn author(name: &str, changed: &[(&str, &str)]) -> Author {
    Author {
        name: name.into(),
        agent: Some(name.to_lowercase()),
        reason: None,
        changed: changed
            .iter()
            .map(|(module, path)| ((*module).to_owned(), (*path).to_owned()))
            .collect(),
    }
}

/// Reads `view` as the change that waits now, with who made it.
fn read_by(waiting: &mut Waiting, view: &Value, origin: Origin) {
    waiting.recheck();
    let serial = waiting.begin_read().unwrap();
    let read = Read::Plan(Box::new(plan_of(view)));
    assert!(waiting.read_told(serial, read, origin));
}

#[test]
fn the_title_names_who_changed_how_many_settings() {
    let fonsos =
        |names: &[&str]| -> Vec<Author> { names.iter().map(|name| author(name, &[])).collect() };
    let titles: [(&[&str], usize, &str); 7] = [
        (&["Cedar"], 3, "Cedar changed 3 settings"),
        (&["Cedar"], 1, "Cedar changed a setting"),
        (&["Cedar", "Mae"], 4, "Cedar and Mae changed 4 settings"),
        (&["Cedar", "Mae", "Finch"], 6, "3 Fonsos changed 6 settings"),
        (&[], 3, "3 settings were changed outside Alfonso"),
        (&[], 1, "A setting was changed outside Alfonso"),
        (&[], 0, "Settings were changed outside Alfonso"),
    ];
    for (names, settings, words) in titles {
        assert_eq!(title(&fonsos(names), settings), words);
    }
    let lines: [(&[&str], &str, &str); 3] = [
        (&["Cedar"], "By Cedar", "Cedar is told your answer."),
        (
            &["Cedar", "Mae"],
            "By Cedar and Mae",
            "Cedar and Mae are told your answer.",
        ),
        (
            &["Cedar", "Mae", "Finch"],
            "By 3 Fonsos",
            "The 3 Fonsos are told your answer.",
        ),
    ];
    for (names, by_words, told_words) in lines {
        let authors = fonsos(names);
        assert_eq!(by(&authors).as_deref(), Some(by_words));
        assert_eq!(told(&authors).as_deref(), Some(told_words));
    }
    assert_eq!((by(&[]), told(&[])), (None, None));
}

#[test]
fn the_review_says_who_made_the_changes_and_why() {
    let (state, names) = drawn_state();
    let mut waiting = Waiting::default();
    let mut cedar = author("Cedar", &[]);
    cedar.reason = Some("  Long chats got crowded.\n".into());
    let origin = Origin {
        authors: vec![cedar.clone()],
        came_in: None,
    };
    read_by(&mut waiting, &drawn_view(), origin);
    waiting.open_review();
    let view = waiting.review(&state, &names, &|_| None).unwrap();
    assert_eq!(view.title, "Cedar changed 3 settings");
    assert_eq!(view.agent.as_deref(), Some("cedar"));
    assert_eq!(
        view.reasons,
        [Reason {
            heading: "Cedar\u{2019}s reason".into(),
            words: "\u{201c}Long chats got crowded.\u{201d}".into(),
        }]
    );
    assert_eq!(view.told.as_deref(), Some("Cedar is told your answer."));
    let authors = |view: &ReviewView| -> Vec<Option<String>> {
        view.groups
            .iter()
            .flat_map(|group| &group.rows)
            .map(|row| row.by.clone())
            .collect()
    };
    assert_eq!(
        authors(&view),
        [None, None, None],
        "the title names the one"
    );
    assert_eq!(waiting.approval().unwrap().agent.as_deref(), Some("cedar"));

    // With several, each row names its own, and no creature stands for all.
    cedar.changed = author("", &[("magic-context", "/clock_note")]).changed;
    let mae = author(
        "Mae",
        &[
            ("magic-context", "/rerank/top_n"),
            ("fusiform", "/catalog/store_url"),
        ],
    );
    let mut waiting = Waiting::default();
    let origin = Origin {
        authors: vec![cedar, mae],
        came_in: None,
    };
    read_by(&mut waiting, &drawn_view(), origin);
    waiting.open_review();
    let view = waiting.review(&state, &names, &|_| None).unwrap();
    assert_eq!(view.agent, None);
    let mae = || Some("By Mae".to_owned());
    assert_eq!(authors(&view), [Some("By Cedar".into()), mae(), mae()]);
    assert_eq!(
        view.groups[0].rows[0].spoken,
        "Clock note interval: 30m to 1h. By Cedar"
    );
}

#[test]
fn a_change_for_one_project_names_it_beside_the_same_change_for_another() {
    let (state, names) = drawn_state();
    let mut view = drawn_view();
    let mut one = view["plan"]["changeset"]["fields"][0].clone();
    one["project_id"] = json!("one");
    let mut two = one.clone();
    two["project_id"] = json!("two");
    view["plan"]["changeset"]["fields"] = json!([one, two]);
    let mut waiting = waiting(view);
    waiting.open_review();
    let project = |id: &str| (id == "one").then(|| "Billing".to_owned());
    let view = waiting.review(&state, &names, &project).unwrap();
    let places: Vec<_> = view.groups[0]
        .rows
        .iter()
        .map(|row| row.place.as_deref())
        .collect();
    assert_eq!(
        places,
        [Some("Only in Billing"), Some("Only in one project")]
    );
}

#[test]
fn what_loosens_a_protection_comes_first_and_says_so() {
    let (mut state, names) = drawn_state();
    let schema = json!({"module_id": "fusiform", "schema_digest": "test", "schema": {
        "type": "object", "properties": {
            "offline": {"type": "boolean", "title": "Stay offline"},
            "size": {"type": "integer", "title": "Size"}}}});
    state.schemas.insert(
        "fusiform".into(),
        Ok(decode_schema(schema.to_string().as_bytes()).unwrap()),
    );
    let mut view = drawn_view();
    let fields = view["plan"]["changeset"]["fields"].as_array_mut().unwrap();
    fields.pop();
    fields.push(field("fusiform", "/size", json!(1), json!(2), "live"));
    fields.push(field(
        "fusiform",
        "/offline",
        json!(true),
        json!(false),
        "live",
    ));
    let row = |module: &str, path: &str, direction: &str| json!({"module_id": module, "path": path, "direction": direction});
    view["field_directions"] = json!([
        row("magic-context", "/clock_note", "unknown"),
        row("magic-context", "/rerank/top_n", "tightens"),
        row("fusiform", "/offline", "loosens"),
    ]);
    let mut waiting = waiting(view);
    waiting.open_review();
    let shown = waiting.review(&state, &names, &|_| None).unwrap();
    let rows: Vec<_> = shown
        .groups
        .iter()
        .flat_map(|group| &group.rows)
        .map(|row| (row.path.as_str(), row.loosens))
        .collect();
    assert_eq!(
        rows,
        [
            ("/offline", true),
            ("/size", false),
            ("/clock_note", false),
            ("/rerank/top_n", false),
        ]
    );
    assert_eq!(
        shown.groups[0].rows[0].spoken,
        "Stay offline: On to Off. Loosens a protection"
    );

    // The list of what counts once the protection is off says the switch the
    // same way; a card's plan keeps the value the file holds.
    let fields = &waiting.change().unwrap().plan.fields;
    let offline = |groups: Vec<Group>| {
        let mut rows = groups.into_iter().flat_map(|group| group.rows);
        let row = rows.find(|row| row.path == "/offline").unwrap();
        (row.old, row.new)
    };
    let said = |old: &str, new: &str| (old.to_owned(), new.to_owned());
    assert_eq!(
        offline(waiting_groups(fields, &state, &names, &|_| None)),
        said("On", "Off")
    );
    assert_eq!(
        offline(plan_groups(
            fields,
            &[],
            None,
            &state,
            &names,
            &|_| None,
            true
        )),
        said("true", "false")
    );
}

/// A list that grew while it was open shows at once. Neither press begun for
/// the old list approves or undoes the new one, and the line that says so
/// stays until the person presses for the new list.
#[test]
fn more_changes_show_at_once_and_a_press_for_the_old_list_sends_nothing() {
    let (state, names) = drawn_state();
    let origin = |came_in| Origin {
        authors: vec![author("Cedar", &[])],
        came_in,
    };
    let mut waiting = Waiting::default();
    read_by(&mut waiting, &card_view(), origin(None));
    waiting.open_review();
    let before = waiting.review(&state, &names, &|_| None).unwrap();
    let old = [Act::Approve, Act::Undo].map(|act| (act, waiting.operation(act).unwrap()));

    let mut next = drawn_view();
    next["digest"] = json!("sha256:one-more");
    read_by(&mut waiting, &next, origin(Some(1)));
    for (act, old) in &old {
        assert_eq!(waiting.send(*act, old), None);
    }
    let after = waiting.review(&state, &names, &|_| None).unwrap();
    assert_eq!(after.title, "Cedar changed 3 settings");
    assert_eq!(
        after.came_in.as_deref(),
        Some("1 more change came in. Please look again.")
    );
    assert_ne!(before.list, after.list, "the buttons are new ones");
    assert!(!after.review_again);
    assert_eq!(
        waiting.operation(Act::Approve).unwrap().target,
        "sha256:one-more"
    );

    // Two more on top of the one not looked at yet.
    next["digest"] = json!("sha256:three-more");
    read_by(&mut waiting, &next, origin(Some(2)));
    let view = waiting.review(&state, &names, &|_| None).unwrap();
    assert_eq!(
        view.came_in.as_deref(),
        Some("3 more changes came in. Please look again.")
    );
    let approve = waiting.operation(Act::Approve).unwrap();
    let sent = waiting.send(Act::Approve, &approve).unwrap();
    assert_eq!(sent.digest, "sha256:three-more");
    let view = waiting.review(&state, &names, &|_| None).unwrap();
    assert_eq!(view.came_in, None);

    // One that comes in during the computer's own check waits for the answer.
    next["digest"] = json!("sha256:during");
    read_by(&mut waiting, &next, origin(Some(1)));
    assert_eq!(waiting.operation(Act::Approve), None);
    waiting.answered(&sent, Answer::Changed);
    let view = waiting.review(&state, &names, &|_| None).unwrap();
    assert!(view.came_in.is_some() && !view.review_again);
    assert_eq!(
        waiting.operation(Act::Approve).unwrap().target,
        "sha256:during"
    );
}

/// A plan the person approves on a card says whom each change is for and
/// never lists two of them as one, where a file change's review does.
#[test]
fn a_cards_plan_names_each_changes_project_and_merges_nothing() {
    let change = |project: Option<&str>, new: Option<Value>, apply: &str| ChangedField {
        module_id: "magic-context".into(),
        project_id: project.map(str::to_owned),
        path: "/clock_note".into(),
        old: Some(json!("30m")),
        new,
        old_source: None,
        new_source: None,
        apply: apply.into(),
        reasons: Vec::new(),
    };
    let hour = || Some(json!("1h"));
    let fields = [
        change(None, hour(), "live"),
        change(Some("one"), hour(), "live"),
        change(Some("two"), hour(), "live"),
        change(Some("unlisted"), hour(), "live"),
        change(Some("other-unlisted"), hour(), "live"),
        change(Some("one"), None, "module_restart"),
    ];
    let name = |id: &str| match id {
        "one" => Some("Billing".to_owned()),
        "two" => Some("Website".to_owned()),
        _ => None,
    };
    let groups = plan_groups(
        &fields,
        &[],
        None,
        &SettingsState::default(),
        &ModuleNames::default(),
        &name,
        true,
    );
    let [group] = groups.as_slice() else {
        panic!("one module")
    };
    let places: Vec<_> = group.rows.iter().map(|row| row.place.as_deref()).collect();
    assert_eq!(
        places,
        [
            None,
            Some("Only in Billing"),
            Some("Only in Website"),
            Some("Only in one project"),
            Some("Only in one project"),
            Some("Only in Billing"),
        ]
    );
    let last = &group.rows[5];
    assert_eq!(last.new, "Default", "a value taken away says what follows");
    let when = last.takes_effect.as_deref().unwrap();
    assert!(last.spoken.ends_with(&format!(". Only in Billing. {when}")));
    assert!(
        group
            .rows
            .iter()
            .all(|row| !row.spoken.contains("unlisted"))
    );
}

#[test]
fn a_local_settings_card_uses_the_held_title_beside_the_exact_path() {
    let (state, names) = drawn_state();
    let empty = SettingsState::default();
    let field = ChangedField {
        module_id: "magic-context".into(),
        project_id: None,
        path: "/clock_note".into(),
        old: Some(json!("30m")),
        new: Some(json!("1h")),
        old_source: None,
        new_source: None,
        apply: "live".into(),
        reasons: Vec::new(),
    };
    let groups = |state, here| {
        plan_groups(
            std::slice::from_ref(&field),
            &[],
            None,
            state,
            &names,
            &|_| None,
            here,
        )
    };
    let local = groups(&state, true);
    assert_eq!(local[0].name, "Context and Memory Manager");
    let shown = &local[0].rows[0];
    assert_eq!(shown.title(), Some("Clock note interval"));
    assert!(shown.spoken.contains("/clock_note"));
    for fallback in [groups(&empty, true), groups(&state, false)] {
        let exact = &fallback[0].rows[0];
        assert_eq!(exact.title(), None);
        assert_eq!(
            (&exact.path, &exact.old, &exact.new),
            (&shown.path, &shown.old, &shown.new)
        );
    }
}

fn sample_025_40(name: &str) -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/core-0.25.40-pretag/config-settings-v1")
        .join(name);
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn a_plan_with_a_waiting_part_shows_its_sentence_under_the_changes() {
    let sentence = "Chat Views is off, so its changed settings wait until it runs again.";
    let mut view = drawn_view();
    view["waiting_modules"] =
        sample_025_40("plan-waiting-module.json")["reply"]["view"]["waiting_modules"].clone();
    let mut waiting = waiting(view);
    let (state, names) = drawn_state();

    // The changes that run still lead to their review.
    assert!(waiting.approval().is_some());
    assert!(waiting.banner("magic-context", "Magic Context").is_some());
    assert!(waiting.touches("magic-context"));

    waiting.open_review();
    let review = waiting.review(&state, &names, &|_| None).unwrap();
    assert_eq!(review.waiting_parts, [sentence]);
    assert!(!review.groups.is_empty());
    assert!(review.undo.is_some());
    assert!(
        review
            .approve
            .as_ref()
            .is_some_and(|button| button.operation.is_some())
    );
    let digest = waiting.change().unwrap().plan.digest.clone();
    assert_eq!(waiting.operation(Act::Approve).unwrap().target, digest);
}

#[test]
fn nothing_to_approve_offers_only_the_waiting_sentences_and_no_write() {
    let sentence = "Chat Views is off, so its changed settings wait until it runs again.";
    let sample_view = sample_025_40("plan-nothing-to-approve.json")["reply"]["view"].clone();
    let (state, names) = drawn_state();

    for with_files in [false, true] {
        let mut view = sample_view.clone();
        if with_files {
            // Even if a view groups the files that changed, nothing in it is
            // this review's to approve.
            view["settings_file_change"] = json!({
                "label": "A settings file changed",
                "files": [
                    file("occipital", "/home/example/cortexkit/occipital.jsonc"),
                    file("demo", "/home/example/cortexkit/demo.jsonc"),
                ]
            });
        }
        let mut waiting = waiting(view);
        assert!(waiting.approval().is_none());
        assert!(
            waiting.banner("occipital", "Chat Views").is_none()
                && waiting.banner("demo", "Demo").is_none()
        );
        assert!(!waiting.touches("occipital") && !waiting.touches("demo"));

        waiting.open_review();
        let review = waiting.review(&state, &names, &|_| None).unwrap();
        assert_eq!(review.waiting_parts, [sentence]);
        assert!(review.approve.is_none() && review.undo.is_none());
        assert!(review.groups.is_empty());
        assert!(review.notice.is_none() && review.about.is_none());
        assert!(review.told.is_none() && review.untold.is_none());
        assert!(review.came_in.is_none() && review.reasons.is_empty());
        assert!(review.failures.is_empty() && !review.review_again);
        assert!(review.waiting.is_none());

        assert_eq!(waiting.operation(Act::Approve), None);
        assert_eq!(waiting.operation(Act::Undo), None);
        let digest = waiting.change().unwrap().plan.digest.clone();
        let forged = crate::gate::Operation {
            kind: "config.apply",
            target: digest,
            choice: APPROVE.into(),
        };
        assert_eq!(waiting.send(Act::Approve, &forged), None);
        assert_eq!(waiting.send(Act::Undo, &forged), None);
        assert!(waiting.sending().is_none());
    }

    // Before `subc-control` carries `nothing_to_approve` (0.52.23), a live
    // view of it arrives with no changed fields and neither member. Empty
    // `fields` alone still keeps Approve away.
    let mut degraded = sample_view;
    degraded["settings_file_change"] = card_view()["settings_file_change"].clone();
    degraded
        .as_object_mut()
        .unwrap()
        .remove("nothing_to_approve");
    degraded.as_object_mut().unwrap().remove("waiting_modules");
    let mut waiting = waiting(degraded);
    assert!(waiting.approval().is_none());
    waiting.open_review();
    let review = waiting.review(&state, &names, &|_| None).unwrap();
    assert!(review.approve.is_none() && review.undo.is_none());
    assert_eq!(waiting.operation(Act::Approve), None);
}
