//! The foot under a module's pages: its count and target, the edits on
//! other pages it names, its Discard and Review… acting on the whole draft
//! from any page, and what it offers after the saved settings changed under
//! a review.

use alfonso_core::gate::Operation;
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::levels::Read;
use alfonso_core::panes::settings::review::{
    ApplyAnswer, CompareState, Comparison, PlanAnswer, PlanId, Waiting,
};
use alfonso_core::panes::spending::settings::{AT_LIMIT, MODULE as SPENDING};
use alfonso_core::wire::settings::{DraftPart, EditAction, Schema};
use serde_json::{Value, json};

use super::edits::{enter, ready, type_over, value, wait_for};
use super::*;
use crate::source::settings_reads::{take_level_apply, take_level_plan, take_shows};

fn reader() -> DraftKey {
    DraftKey::new(sample::READER, Level::User)
}

/// Both halves answered, but they describe different saved revisions.
/// The comparison cannot use either until the person reads again.
#[test]
fn a_split_refresh_can_be_read_again_with_the_keyboard_without_another_plan() {
    let mut rt = ready(sample::READER);
    let key = reader();
    let field = value(&rt, "/limit");
    type_over(&mut rt, &field, "5");
    enter(&mut rt, review::REVIEW);
    let (first, _) = plans(&rt).pop().unwrap();
    rt.update(|s, _| take_level_plan(&mut s.data, &first, PlanAnswer::BaseChanged));
    wait_for(&mut rt, |rt| reads_of(rt, &key).len() == 1);
    let read = reads_of(&rt, &key).pop().unwrap();
    let (schema, shown) = sample::reader();
    let (_, mut above) = sample::with_defaults(schema);
    above.through = Some("fleet".into());
    above.base_generation = shown.base_generation + 1;
    rt.update(|s, _| take_shows(&mut s.data, &read, Some(shown.clone()), Some(above.clone())));
    let opened = comparison(&rt).unwrap();
    rt.update(|s, tx| Driver::close_comparison(s, tx.window_key(), &opened.id));
    settle(&mut rt, 3);
    let retry = format!("settings-foot-read-again-{}", pane_id(&rt.state));
    assert!(disabled(&rt, review::REVIEW));
    assert_eq!(plans(&rt).len(), 1);
    assert_eq!((applies(&rt), discards(&rt)), (0, 0));
    assert!(
        rect_of(&rt, &retry).is_some(),
        "after both replies: {:?}; no Read again link",
        available(&rt)
    );
    enter(&mut rt, &retry);
    wait_for(&mut rt, |rt| reads_of(rt, &key).len() == 2);
    let next = reads_of(&rt, &key).pop().unwrap();
    let mut now = shown;
    now.base_generation = above.base_generation;
    rt.update(|s, _| take_shows(&mut s.data, &next, Some(now), Some(above)));
    wait_for(&mut rt, |rt| has(rt, words::SAVED_CHANGED_COMPARE));
    enter(&mut rt, review::REVIEW);
    assert!(matches!(
        comparison(&rt).unwrap().state,
        CompareState::Fresh(_)
    ));
    assert_eq!(plans(&rt).len(), 1);
    assert_eq!((applies(&rt), discards(&rt)), (0, 0));
}

/// The words of the element drawn under `key`, if one is drawn.
fn said(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.text.clone())
}

/// What the foot's first line says of `count` held edits under Everywhere.
fn summary(rt: &Runtime<App>, module: &str, count: usize) -> String {
    let state = &rt.state.data.settings;
    let module = rules::module_title(
        rules::module_row(state, module).unwrap(),
        &rt.state.data.module_names,
    );
    words::unsaved_at(count, &words::draft_target(&module, words::EVERYWHERE))
}

fn disabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.focusable)
}

fn plans(rt: &Runtime<App>) -> Vec<(PlanId, Value)> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::LevelPlan { id, edits, .. } => {
                Some((id.clone(), serde_json::to_value(edits).unwrap()))
            }
            _ => None,
        })
        .collect()
}

fn applies(rt: &Runtime<App>) -> usize {
    calls(rt)
        .iter()
        .filter(|call| matches!(call, Request::LevelApply { .. }))
        .count()
}

fn discards(rt: &Runtime<App>) -> usize {
    calls(rt)
        .iter()
        .filter(|call| matches!(call, Request::Discard(_)))
        .count()
}

/// Only Spending Tracker has two independent drafts at the same level:
/// its ordinary settings (on two pages here) and the limits in Analytics.
fn two_pages() -> Runtime<App> {
    let schema = module_schema(
        SPENDING,
        json!({
            "limit": {"type":"integer", "title":"Limit", "default":1, "x-ck-level":"simple"},
            "order": {"type":"array", "title":"Order", "items": {"type":"string"}},
            "spend_limits": {"type":"object", "properties": {
                "at_limit": {"type":"string", "enum":["refuse","card"], "default":"refuse"}
            }}
        }),
    );
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, Page::Module(SPENDING.into()));
        let roster = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
        roster.modules.push(serde_json::from_value(json!({
            "module_id": SPENDING, "display_name":"Spending Tracker", "status":"adopted", "gated":true
        })).unwrap());
        sample::install(s, sample::with_defaults(schema));
    });
    rt
}

/// Edits on both pages of the module's draft under Everywhere, beside
/// drafts that must never ride along: the same module under a project,
/// the same module's spending limits, and another module.
fn edits_beside_other_drafts(s: &mut App) -> [DraftKey; 3] {
    let key = DraftKey::new(SPENDING, Level::User);
    let mut forms = s.data.settings.draft_forms(&key).unwrap();
    assert!(forms.stage("/order", EditAction::Set(json!(["b", "a"]))));
    assert!(forms.stage("/limit", EditAction::Set(json!(4))));
    let schema = s.data.settings.schemas[SPENDING].as_ref().unwrap().clone();
    let project = DraftKey::new(SPENDING, Level::Project("P".into()));
    let limits = key.with_part(DraftPart::SpendLimits);
    sample::install_at(s, &limits, sample::with_defaults(schema.clone()));
    let (_, mut shown) = sample::with_defaults(schema);
    shown.project_id = Some("P".into());
    shown.layers.push(
        serde_json::from_value(json!({"layer":"project", "project_id":"P", "document":{}}))
            .unwrap(),
    );
    let mut above = shown.clone();
    above.through = Some("workspace".into());
    Driver::sample_shows(&mut s.data, &project, shown, above);
    let other = DraftKey::new(sample::EMPTY, Level::User);
    sample::install(
        s,
        sample::with_defaults(module_schema(
            sample::EMPTY,
            json!({"limit": {"type":"integer", "default":1}}),
        )),
    );
    for (beside, path, value) in [
        (&project, "/limit", json!(7)),
        (&limits, AT_LIMIT, json!("card")),
        (&other, "/limit", json!(8)),
    ] {
        assert!(
            s.data
                .settings
                .draft_forms(beside)
                .unwrap()
                .stage(path, EditAction::Set(value))
        );
    }
    [project, limits, other]
}

fn module_schema(module: &str, properties: Value) -> Schema {
    alfonso_core::wire::settings::decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module, "schema_digest": "test-schema",
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

/// Review… on the list's page plans the whole Everywhere draft, the edit
/// on the module's page included and named on the foot beforehand, and
/// nothing of the project's, the spending limits' or another module's
/// drafts.
#[test]
fn review_on_one_page_plans_the_whole_draft_and_no_other() {
    let mut rt = two_pages();
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| rect_of(rt, &value(rt, "/limit")).is_some());
    let beside = {
        let mut beside = None;
        rt.update(|s, _| beside = Some(edits_beside_other_drafts(s)));
        beside.unwrap()
    };
    rt.update(|s, tx| go(s, pane, Page::Values(SPENDING.into(), "/order".into()), tx));
    let expected = summary(&rt, SPENDING, 2);
    wait_for(&mut rt, |rt| {
        said(rt, review::SUMMARY).as_deref() == Some(expected.as_str())
    });
    assert_eq!(
        said(&rt, review::OTHER_PAGES).as_deref(),
        Some("Also on other pages: Limit.")
    );
    enter(&mut rt, review::REVIEW);
    let planned = plans(&rt);
    assert_eq!(planned.len(), 1, "one plan for one press");
    let (id, edits) = &planned[0];
    assert_eq!(id.key, DraftKey::new(SPENDING, Level::User));
    let mut edits = edits.as_array().unwrap().clone();
    edits.sort_by_key(|edit| edit["path"].as_str().unwrap().to_owned());
    assert_eq!(
        Value::Array(edits),
        json!([
            {"module_id": SPENDING, "layer":"user", "path":"/limit", "set":4},
            {"module_id": SPENDING, "layer":"user", "path":"/order", "set":["b", "a"]}
        ])
    );
    for key in &beside {
        assert_eq!(rt.state.data.settings.drafts[key].held().len(), 1);
    }
    assert_eq!(applies(&rt) + discards(&rt), 0);
}

/// Discard on the module's page drops the whole draft, the list's edit on
/// its own page included and named first, and leaves every other draft.
#[test]
fn discard_on_one_page_drops_the_whole_draft_and_no_other() {
    let mut rt = two_pages();
    wait_for(&mut rt, |rt| rect_of(rt, &value(rt, "/limit")).is_some());
    let beside = {
        let mut beside = None;
        rt.update(|s, _| beside = Some(edits_beside_other_drafts(s)));
        beside.unwrap()
    };
    let expected = summary(&rt, SPENDING, 2);
    wait_for(&mut rt, |rt| {
        said(rt, review::SUMMARY).as_deref() == Some(expected.as_str())
    });
    assert_eq!(
        said(&rt, review::OTHER_PAGES).as_deref(),
        Some("Also on other pages: Order.")
    );
    enter(&mut rt, review::DISCARD);
    assert!(
        !rt.state
            .data
            .settings
            .drafts
            .contains_key(&DraftKey::new(SPENDING, Level::User))
    );
    for key in &beside {
        assert_eq!(rt.state.data.settings.drafts[key].held().len(), 1);
    }
    assert!(plans(&rt).is_empty());
    assert_eq!(applies(&rt) + discards(&rt), 0);
}

/// A value to fix that sits on another page, deeper than the depth switch
/// shows, keeps Review… from planning anything. The foot still says where
/// the draft is saved, names the edits on the other page, and its fix link
/// opens that page with the setting revealed and holding the keyboard,
/// the switch left where it was.
#[test]
fn a_hidden_value_to_fix_blocks_review_and_its_link_reveals_it() {
    let mut rt = sample_form(json!({
        "limit": {"type":"integer", "title":"Limit", "default":1, "x-ck-level":"simple"},
        "tuning": {"type":"integer", "title":"Tuning", "minimum":0, "maximum":10,
            "x-ck-level":"expert"},
        "order": {"type":"array", "title":"Order", "items": {"type":"string"},
            "x-ck-level":"simple"}
    }));
    let pane = pane_id(&rt.state);
    wait_for(&mut rt, |rt| rect_of(rt, &value(rt, "/limit")).is_some());
    rt.update(|s, tx| pick_depth(s, pane, Depth::Simple, tx));
    let tuning = value(&rt, "/tuning");
    wait_for(&mut rt, |rt| rect_of(rt, &tuning).is_none());
    let key = reader();
    rt.update(|s, tx| {
        let mut forms = s.data.settings.draft_forms(&key).unwrap();
        assert!(forms.stage("/limit", EditAction::Set(json!(4))));
        assert!(forms.type_value("/tuning", "50"));
        go(
            s,
            pane,
            Page::Values(sample::READER.into(), "/order".into()),
            tx,
        );
    });
    let before = rt.state.data.settings.drafts[&key].clone();
    assert_eq!(before.issues().len(), 1);
    let expected = summary(&rt, sample::READER, 1);
    wait_for(&mut rt, |rt| {
        said(rt, review::SUMMARY).as_deref() == Some(expected.as_str())
    });
    assert_eq!(
        said(&rt, review::OTHER_PAGES).as_deref(),
        Some("On other pages: Limit and Tuning.")
    );
    assert!(has(&rt, &words::fix_count(1)));
    assert!(disabled(&rt, review::REVIEW));
    rt.update(|s, _| Driver::review_level(s, crate::state::FIRST, &key));
    settle(&mut rt, 3);
    assert!(plans(&rt).is_empty(), "a value to fix plans nothing");

    enter(&mut rt, "settings-fix-count");
    wait_for(&mut rt, |rt| focused(rt, &tuning));
    assert_eq!(
        rt.state.windows.first().panes.settings.page,
        Page::Module(sample::READER.into())
    );
    assert_eq!(depth(&rt.state), Depth::Simple);
    assert_eq!(rt.state.data.settings.drafts[&key], before);
    assert!(plans(&rt).is_empty());
}

/// A module's very long name wraps on the foot of a narrow window, and
/// Discard and Review… keep their room at the bar's end.
#[test]
fn a_long_module_name_wraps_and_leaves_discard_and_review_in_sight() {
    let mut rt = window_of((980., 640.));
    rt.update(|s, _| {
        s.settings_reads.calls = Some(Vec::new());
        s.settings_reads.now = Some(std::time::Instant::now());
        linked(s);
        sample::long(s);
    });
    let key = DraftKey::new(sample::FLEXIBLE, Level::User);
    wait_for(&mut rt, |rt| rect_of(rt, &value(rt, "/max_runs")).is_some());
    rt.update(|s, _| {
        assert!(
            s.data
                .settings
                .draft_forms(&key)
                .unwrap()
                .stage("/max_runs", EditAction::Set(json!(5)))
        );
    });
    let state = &rt.state.data.settings;
    let module = rules::module_title(
        rules::module_row(state, sample::FLEXIBLE).unwrap(),
        &rt.state.data.module_names,
    );
    let expected = words::unsaved_at(1, &words::draft_target(&module, words::EVERYWHERE));
    wait_for(&mut rt, |rt| {
        said(rt, review::SUMMARY).as_deref() == Some(expected.as_str())
    });
    let [x, _, w, h] = rect_of(&rt, review::SUMMARY).unwrap();
    let [discard_x, _, discard_w, _] = rect_of(&rt, review::DISCARD).unwrap();
    let [review_x, _, review_w, review_h] = rect_of(&rt, review::REVIEW).unwrap();
    assert!(h > 2. * review_h, "the name wraps onto more lines: {h}");
    assert!(x + w <= discard_x, "the words end before Discard");
    assert!(discard_w > 0. && discard_x + discard_w <= review_x);
    assert!(
        review_w > 0. && review_x + review_w <= 980.,
        "Review… stays in sight"
    );
}

/// The sample reader's settings as read again, unchanged and at the same
/// generation as before. No frame runs, so the driver hasn't yet started
/// any read that this answer lets it start.
fn answer_again(rt: &mut Runtime<App>, read: &Read) {
    rt.update(|s, _| {
        let (schema, shown) = sample::reader();
        let (_, mut above) = sample::with_defaults(schema);
        above.base_generation = shown.base_generation;
        above.through = Some("fleet".into());
        take_shows(&mut s.data, read, Some(shown), Some(above));
    });
}

/// Whether the window may review the sample reader's draft now, or why not.
fn available(rt: &Runtime<App>) -> Result<(), Waiting> {
    let s = &rt.state;
    Driver::level_review(&s.data).available(
        &s.data.settings,
        Driver::level_reads(&s.data),
        &reader(),
        Driver::owner(s, crate::state::FIRST),
    )
}

fn reads_of(rt: &Runtime<App>, key: &DraftKey) -> Vec<Read> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::Shows(read) if read.key() == key => Some(read.clone()),
            _ => None,
        })
        .collect()
}

fn comparison(rt: &Runtime<App>) -> Option<Comparison> {
    let s = &rt.state;
    Driver::level_review(&s.data).comparison(
        &s.data.settings,
        Driver::level_reads(&s.data),
        &reader(),
        Driver::owner(s, crate::state::FIRST),
    )
}

/// Subconscious refuses the approval because the saved settings changed
/// under it, at the same generation. Its digest is given back once and a
/// press saved from its Approve never sends it again. Review stays
/// unavailable while only the read already under way answers. Once a read
/// begun after the refusal is in, Review… opens the comparison and plans
/// nothing; the person's Revise draft… keeps the edit, sends nothing, and
/// only the next press of Review… plans again.
#[test]
fn a_same_generation_conflict_with_a_fresh_read_allows_revision_and_a_new_review() {
    let mut rt = ready(sample::READER);
    let key = reader();
    let field = value(&rt, "/limit");
    type_over(&mut rt, &field, "5");
    enter(&mut rt, review::REVIEW);
    let (first, _) = plans(&rt).pop().unwrap();
    rt.update(|s, _| take_level_plan(&mut s.data, &first, PlanAnswer::Plan(sample::limit_plan(5))));
    enter(&mut rt, crate::dialog::settings_review::APPLY);
    let (sent, operation): (_, Operation) = calls(&rt)
        .iter()
        .find_map(|call| match call {
            Request::LevelApply { id, operation } => Some((id.clone(), operation.clone())),
            _ => None,
        })
        .unwrap();
    // A read is under way when the refusal comes.
    rt.update(|s, _| Driver::read_again(s, crate::state::FIRST, &key));
    settle(&mut rt, 3);
    let in_flight = reads_of(&rt, &key).pop().unwrap();
    rt.update(|s, _| take_level_apply(&mut s.data, &sent, ApplyAnswer::BaseChanged));
    settle(&mut rt, 3);
    let given_back: Vec<&String> = calls(&rt)
        .iter()
        .filter_map(|call| match call {
            Request::Discard(digest) => Some(digest),
            _ => None,
        })
        .collect();
    assert_eq!(
        given_back,
        [&operation.target],
        "the refused plan goes back once"
    );

    // The review that met the change is the window's comparison now.
    let opened = comparison(&rt).expect("the review goes on as a comparison");
    assert_eq!(opened.state, CompareState::Reading);
    rt.update(|s, tx| Driver::close_comparison(s, tx.window_key(), &opened.id));
    wait_for(&mut rt, |rt| has(rt, words::SAVED_CHANGED_READING));
    assert!(disabled(&rt, review::REVIEW));
    let expected = summary(&rt, sample::READER, 1);
    assert_eq!(
        said(&rt, review::SUMMARY).as_deref(),
        Some(expected.as_str())
    );

    // The read under way when the refusal came answers: it proves nothing,
    // even before the driver begins the read that follows it.
    answer_again(&mut rt, &in_flight);
    assert_eq!(available(&rt), Err(Waiting::Rereading));
    rt.update(|s, _| Driver::review_level(s, crate::state::FIRST, &key));
    assert!(
        comparison(&rt).is_none(),
        "Review… opens no comparison over it"
    );
    settle(&mut rt, 3);
    assert!(has(&rt, words::SAVED_CHANGED_READING));
    assert!(disabled(&rt, review::REVIEW));
    assert!(comparison(&rt).is_none());
    assert_eq!(plans(&rt).len(), 1, "a stale read plans nothing");
    // A press saved from the refused review's Approve sends nothing.
    let old = first.clone();
    let target = operation.clone();
    rt.update(move |s, tx| {
        Driver::approve_level(s, &old, crate::dialog::settings_review::APPLY, target, tx)
    });
    settle(&mut rt, 3);
    assert_eq!(applies(&rt), 1);

    // The read begun after the refusal, at the same generation.
    wait_for(&mut rt, |rt| reads_of(rt, &key).len() == 2);
    let fresh = reads_of(&rt, &key).pop().unwrap();
    assert_ne!(fresh, in_flight);
    answer_again(&mut rt, &fresh);
    wait_for(&mut rt, |rt| has(rt, words::SAVED_CHANGED_COMPARE));
    assert!(!disabled(&rt, review::REVIEW));
    let generation = rt.state.data.settings.drafts[&key].base_generation();
    enter(&mut rt, review::REVIEW);
    assert_eq!(
        plans(&rt).len(),
        1,
        "Review\u{2026} compares and plans nothing"
    );
    let Some(Comparison {
        state: CompareState::Fresh(revision),
        ..
    }) = comparison(&rt)
    else {
        panic!("the comparison should show the read after the refusal");
    };
    rt.update(|s, tx| Driver::revise_level(s, tx.window_key(), &revision));
    settle(&mut rt, 3);
    assert!(comparison(&rt).is_none());
    assert!(!has(&rt, words::SAVED_CHANGED_COMPARE));
    assert_eq!(
        rt.state.data.settings.drafts[&key].held()[0].action,
        EditAction::Set(json!(5))
    );
    assert_eq!(
        rt.state.data.settings.drafts[&key].base_generation(),
        generation
    );
    assert_eq!(plans(&rt).len(), 1, "revising plans nothing");
    assert_eq!((applies(&rt), discards(&rt)), (1, 1));

    enter(&mut rt, review::REVIEW);
    let planned = plans(&rt);
    assert_eq!(planned.len(), 2);
    let (second, edits) = planned.last().unwrap().clone();
    assert_ne!(second, first);
    assert_eq!(edits, planned[0].1);
    assert!(calls(&rt).iter().any(|call| matches!(
        call,
        Request::LevelPlan { id, bases, .. } if *id == second && bases[sample::READER] == generation
    )));
}
