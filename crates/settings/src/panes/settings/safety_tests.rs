use std::collections::BTreeMap;

use super::*;
use crate::wire::settings::safety::{decode_level_plans, decode_levels, decode_question};
use crate::wire::settings::{Show, decode_plan, decode_show};

fn sample(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/config-settings-v1")
        .join(name);
    std::fs::read(path).unwrap()
}

fn json(name: &str) -> Value {
    serde_json::from_slice(&sample(name)).unwrap()
}

/// The pinned reply with directions: every setting at Balanced.
fn balanced() -> Levels {
    decode_levels(&sample("safety-levels-directions.reply.json")).unwrap()
}

/// The pinned Locked plans: one sealed plan, or one plan per file.
fn plans(name: &str) -> Vec<PlanView> {
    json(name)["reply"]["plans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|view| {
            decode_plan(
                serde_json::json!({"op": "config.plan_level", "view": view})
                    .to_string()
                    .as_bytes(),
            )
            .unwrap()
        })
        .collect()
}

fn page(levels: Levels) -> Safety {
    let mut page = Safety::default();
    let Some(Request::Read { serial }) = page.begin_read() else {
        panic!("the first read");
    };
    let question = decode_question(&sample("safety-question-defaults.reply.json")).unwrap();
    assert!(page.read_answered(serial, Read::Levels(Box::new(levels)), Some(question)));
    page
}

fn all_plans(name: &str) -> Vec<PlanView> {
    decode_level_plans(&serde_json::to_vec(&json(name)["reply"]).unwrap()).unwrap()
}

fn recorded_refusals(name: &str) -> Vec<PlanView> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/config-level-refusals-pretag")
        .join(name);
    let recording: Value = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    decode_level_plans(&serde_json::to_vec(&recording["reply"]).unwrap()).unwrap()
}

fn plans_with_refusals() -> (PlanView, PlanView) {
    let [good, refused] = recorded_refusals("plan-level-all-stamped-partial-refusal.json")
        .try_into()
        .unwrap();
    (good, refused)
}

fn review_for(page: &mut Safety, level: SafetyLevel) -> u64 {
    page.pick(level);
    let Some(Request::Review {
        serial,
        level: wanted,
    }) = page.begin_review()
    else {
        panic!("expected a level review read");
    };
    assert_eq!(wanted, level);
    assert!(
        page.operation().is_none(),
        "nothing can apply during the read"
    );
    serial
}

#[test]
fn safety_level_all_is_only_read_when_the_service_declares_it() {
    use crate::wire::settings::lifecycle::description;

    let mut old = page(balanced());
    old.pick(SafetyLevel::Locked);
    old.describe(None);
    assert!(old.operation().is_none());
    let described = description(&["settings-protection/v1".into()], None);
    old.describe(Some(described.plan_level_all));
    assert!(old.begin_review().is_none());
    assert!(matches!(
        old.send_apply(&old.operation().unwrap()),
        Some(Request::Plan { .. })
    ));

    let mut current = page(balanced());
    let described = description(&["config-level-all/v1".into()], None);
    current.describe(Some(described.plan_level_all));
    review_for(&mut current, SafetyLevel::Balanced);
}

/// While the link is down and until the service has answered again, the page
/// keeps the review it showed, and nothing can be applied from it.
#[test]
fn a_lost_connection_leaves_the_review_in_sight_without_an_apply() {
    let mut old = page(balanced());
    old.pick(SafetyLevel::Locked);
    assert!(old.operation().is_some());
    old.describe(None);
    assert!(old.draws_legacy());
    assert!(old.operation().is_none());
    old.describe(Some(false));
    assert!(old.draws_legacy());
    assert!(old.operation().is_some());

    let mut all = page(balanced());
    all.describe(Some(true));
    let serial = review_for(&mut all, SafetyLevel::Locked);
    let plans = || Planned::Plans(all_plans("plan-level-all-stamped.json"));
    assert!(all.review_answered(serial, plans()));
    let changes = |page: &Safety| page.drawn_review().unwrap().unwrap().changes.len();
    assert_eq!(changes(&all), 7);
    // Twice, the second time before the new review was read.
    for _ in 0..2 {
        all.describe(None);
        assert_eq!(changes(&all), 7);
        assert!(!all.draws_legacy());
        assert!(all.review().is_none());
        assert!(all.operation().is_none());
        all.describe(Some(true));
        assert_eq!(changes(&all), 7);
        assert!(all.operation().is_none());
    }
    let serial = review_for(&mut all, SafetyLevel::Locked);
    assert!(all.review_answered(serial, plans()));
    assert!(all.operation().is_some());

    // Another level's review isn't the one from before.
    all.describe(None);
    all.pick(SafetyLevel::Open);
    assert!(all.drawn_review().is_none());
}

/// Until the levels were read once, the page has shown no review to keep.
#[test]
fn before_the_first_read_a_lost_connection_draws_no_review() {
    let mut page = Safety::default();
    page.describe(None);
    assert!(!page.draws_legacy());
    assert!(page.drawn_review().is_none());
}

#[test]
fn safety_level_all_separates_changes_from_written_defaults_and_undo_removes_them() {
    let mut page = page(balanced());
    page.describe(Some(true));
    let serial = review_for(&mut page, SafetyLevel::Locked);
    let plans = all_plans("plan-level-all-stamped.json");
    let digest = plans[0].digest.clone();
    assert!(page.review_answered(serial, Planned::Plans(plans)));
    let review = page.review().unwrap().unwrap();
    assert_eq!(review.changes.len(), 7);
    assert_eq!(review.written.len(), 1);
    assert_eq!(review.written[0].module_id, "sample-sync");
    assert_eq!(review.written[0].title, "confirm");
    assert_eq!(review.written[0].to, "stays as it is, also after updates");
    let op = page.operation().unwrap();
    assert_eq!(op.kind, APPLY_ALL_KIND);
    let Some(Request::Apply {
        press,
        digest: sent,
    }) = page.send_apply(&op)
    else {
        panic!("the reviewed plan should apply directly");
    };
    assert_eq!(sent, digest);
    let Some(Request::Shows { serial, modules }) =
        page.applied(press, &digest, Answer::Applied(3)).pop()
    else {
        panic!("expected a read of the written files");
    };
    assert!(modules.iter().any(|module| module == "sample-sync"));
    assert_eq!(page.shown(serial, Ok(left())), None);
    let undo = page.undo_operation().unwrap();
    let Some(Request::Shows { serial, .. }) = page.send_undo(&undo) else {
        panic!("expected Undo’s bases");
    };
    let Some(Request::UndoPlan { edits, .. }) = page.shown(serial, Ok(left())) else {
        panic!("expected the edits that put back every setting");
    };
    assert_eq!(edits.len(), 8);
    assert!(edits.iter().any(|edit| edit.module_id == "sample-sync"
        && edit.path == "/confirm"
        && edit.action == EditAction::Remove));
}

#[test]
fn safety_level_all_applies_only_the_reviewed_changes_in_either_reply_order() {
    let (good, refused) = plans_with_refusals();
    for plans in [
        vec![good.clone(), refused.clone()],
        vec![refused.clone(), good.clone()],
    ] {
        let mut levels = balanced();
        levels
            .entries
            .iter_mut()
            .find(|entry| entry.module_id == "sample-reports")
            .unwrap()
            .display_name = "Sample reports".into();
        let mut page = page(levels);
        page.describe(Some(true));
        let serial = review_for(&mut page, SafetyLevel::Locked);
        assert!(page.review_answered(serial, Planned::Plans(plans)));
        let review = page.review().unwrap().unwrap();
        assert_eq!(review.changes.len(), 7);
        assert!(review.written.is_empty());
        assert_eq!(review.refused.len(), 1);
        let part = &review.refused[0];
        assert_eq!(part.module_id, "sample-reports");
        assert_eq!(part.display_name.as_deref(), Some("Sample reports"));
        assert_eq!(part.sentences, ["the module refused this field"]);

        let op = page.operation().unwrap();
        assert_eq!(op.target, format!("locked:{}", good.digest));
        let Some(Request::Apply { press, digest }) = page.send_apply(&op) else {
            panic!("the review should apply the good plan");
        };
        assert_eq!(digest, good.digest);
        let next = page.applied(press, &digest, Answer::Applied(3));
        assert!(matches!(next.as_slice(), [Request::Shows { modules, .. }]
            if modules.iter().all(|id| id != "sample-reports")));
    }
}

#[test]
fn safety_level_all_can_show_refusals_without_an_apply() {
    let plans = recorded_refusals("plan-level-all-stamped-only-refusals.json");
    let mut page = page(balanced());
    page.describe(Some(true));
    let serial = review_for(&mut page, SafetyLevel::Locked);
    assert!(page.review_answered(serial, Planned::Plans(plans)));
    let review = page.review().unwrap().unwrap();
    assert!(review.changes.is_empty());
    assert!(review.written.is_empty());
    assert!(!review.has_writes());
    assert_eq!(review.refused.len(), 1);
    assert!(page.operation().is_none());
}

#[test]
fn safety_level_all_lists_each_parts_distinct_refusal_sentences_together() {
    let mut plans = recorded_refusals("plan-level-all-stamped-only-refusals.json");
    let refusals = &mut plans[0].refusals;
    let mut repeated = refusals[0].clone();
    repeated.path = "/exports".into();
    refusals.push(repeated.clone());
    repeated.message = "Scheduled reports need a separate review.".into();
    refusals.push(repeated);
    let mut page = page(balanced());
    page.describe(Some(true));
    let serial = review_for(&mut page, SafetyLevel::Locked);
    assert!(page.review_answered(serial, Planned::Plans(plans)));
    let review = page.review().unwrap().unwrap();
    assert_eq!(review.refused.len(), 1);
    assert_eq!(
        review.refused[0].sentences,
        [
            "the module refused this field",
            "Scheduled reports need a separate review."
        ]
    );
}

#[test]
fn safety_level_all_rejects_mixed_fields_and_refusals_or_two_refusal_views() {
    let (good, refused) = plans_with_refusals();
    let mut mixed = good.clone();
    mixed.refusals.clone_from(&refused.refusals);
    let mut second_refused = refused.clone();
    second_refused.digest = good.digest.clone();
    for plans in [vec![mixed], vec![refused, second_refused]] {
        let mut page = page(balanced());
        page.describe(Some(true));
        let serial = review_for(&mut page, SafetyLevel::Locked);
        assert!(page.review_answered(serial, Planned::Plans(plans)));
        assert!(matches!(page.review(), Some(Err(_))));
        assert!(page.operation().is_none());
    }
}

#[test]
fn safety_level_all_applies_when_values_only_need_writing_but_not_for_empty_plans() {
    let mut page = page(balanced());
    page.describe(Some(true));
    let old = review_for(&mut page, SafetyLevel::Locked);
    let serial = review_for(&mut page, SafetyLevel::Balanced);
    assert!(!page.review_answered(
        old,
        Planned::Plans(all_plans("plan-level-all-stamped.json"))
    ));
    assert!(page.operation().is_none());
    let plans = all_plans("plan-level-all-only-written.json");
    let digest = plans[0].digest.clone();
    assert!(page.review_answered(serial, Planned::Plans(plans)));
    let review = page.review().unwrap().unwrap();
    assert!(review.changes.is_empty());
    assert_eq!(review.written.len(), 7);
    let drawn = page
        .operation()
        .expect("matching defaults still need writing");
    assert_eq!(drawn.target, format!("balanced:{digest}"));

    page.pick(SafetyLevel::Careful);
    let serial = review_for(&mut page, SafetyLevel::Balanced);
    assert!(page.review_answered(serial, Planned::Plans(Vec::new())));
    assert!(page.operation().is_none(), "there is nothing to write");
    assert!(page.send_apply(&drawn).is_none());
}

#[test]
fn safety_level_all_checks_every_drawn_digest_and_does_not_repeat_a_lost_apply() {
    let mut page = page(balanced());
    page.describe(Some(true));
    let serial = review_for(&mut page, SafetyLevel::Locked);
    let mut plans = all_plans("plan-level-all-unstamped.json");
    assert!(page.review_answered(serial, Planned::Plans(plans.clone())));
    let drawn = page.operation().unwrap();
    assert!(drawn.target.ends_with(&plans[2].digest));

    page.settings_changed(Some("sample-sync"));
    assert!(page.send_apply(&drawn).is_none());
    let Some(Request::Read { serial }) = page.begin_read() else {
        panic!("expected a refresh")
    };
    page.read_answered(serial, Read::Levels(Box::new(balanced())), None);
    let serial = review_for(&mut page, SafetyLevel::Locked);
    plans[2].digest = all_plans("plan-level-all-stamped.json")[0].digest.clone();
    assert!(page.review_answered(serial, Planned::Plans(plans.clone())));
    assert!(
        page.send_apply(&drawn).is_none(),
        "even a write-only digest must match"
    );

    let fresh = page.operation().unwrap();
    let Some(Request::Apply { press, digest }) = page.send_apply(&fresh) else {
        panic!("expected the first of the reviewed plans");
    };
    assert_eq!(digest, plans[0].digest);
    assert_eq!(
        page.applied(press, &digest, Answer::Applied(1)),
        [Request::Apply {
            press,
            digest: plans[1].digest.clone(),
        }]
    );
    assert_eq!(
        page.applied(press, &plans[1].digest, Answer::Applied(2)),
        [Request::Apply {
            press,
            digest: plans[2].digest.clone(),
        }]
    );
    assert!(
        page.applied(press, &plans[2].digest, Answer::Lost)
            .is_empty()
    );
    assert!(matches!(page.begin_read(), Some(Request::Read { .. })));
    assert!(page.operation().is_none());
}

#[test]
fn safety_level_all_cannot_review_a_workspace_or_project_write() {
    let plans = all_plans("plan-level-all-only-written.json");
    for workspace in [true, false] {
        let mut page = page(balanced());
        page.describe(Some(true));
        let serial = review_for(&mut page, SafetyLevel::Balanced);
        let mut out_of_scope = plans.clone();
        let field = &mut out_of_scope[0].fields[0];
        if workspace {
            field.new_source = Some("workspace".into());
        } else {
            field.project_id = Some("project".into());
        }
        assert!(page.review_answered(serial, Planned::Plans(out_of_scope)));
        assert!(matches!(page.review(), Some(Err(_))));
        assert!(page.operation().is_none());
    }
}

/// Presses Apply on `level` and gives the plan request's press id.
fn press(page: &mut Safety, level: SafetyLevel) -> u64 {
    page.pick(level);
    let operation = page.operation().unwrap();
    match page.send_apply(&operation) {
        Some(Request::Plan { press, level: sent }) => {
            assert_eq!(sent, level);
            press
        }
        other => panic!("no plan request: {other:?}"),
    }
}

fn set_direction(levels: &mut Levels, path: &str, level: SafetyLevel, direction: Direction) {
    let mut reply = json("safety-levels-directions.reply.json");
    for entry in reply["entries"].as_array_mut().unwrap() {
        if entry["path"] == path && entry["module_id"] == "daemon" {
            entry["levels"][level.id()]["direction"] = Value::from(match direction {
                Direction::Tightens => "tightens",
                Direction::Loosens => "loosens",
                Direction::Same => "same",
                Direction::Unknown => "unknown",
            });
        }
    }
    *levels = decode_levels(reply.to_string().as_bytes()).unwrap();
}

#[test]
fn a_level_that_only_tightens_applies_without_asking() {
    let levels = balanced();
    let careful = SafetyLevel::Careful;
    assert_eq!(changes(&levels, careful).len(), 2);
    assert_eq!(check(&levels, careful), Check::None);
    assert_eq!(
        foot_words(careful, 2, Check::None),
        "Careful changes 2 settings. It only makes rules stricter, so it applies without asking."
    );
    assert_eq!(apply_button(careful, Check::None), "Apply Careful");
}

#[test]
fn a_level_with_any_unknown_direction_may_ask() {
    let mut levels = balanced();
    set_direction(
        &mut levels,
        "/confirm_update_undo",
        SafetyLevel::Careful,
        Direction::Unknown,
    );
    let careful = SafetyLevel::Careful;
    assert_eq!(check(&levels, careful), Check::MayAsk);
    assert_eq!(
        foot_words(careful, 2, check(&levels, careful)),
        "Careful changes 2 settings. This computer may ask you to verify it\u{2019}s you."
    );
}

#[test]
fn a_level_that_loosens_asks_to_verify_its_you_on_its_button() {
    let levels = balanced();
    let open = SafetyLevel::Open;
    assert_eq!(check(&levels, open), Check::Asks(2));
    assert_eq!(
        foot_words(open, 2, Check::Asks(2)),
        "Open changes 2 settings. It loosens 2 of them, so this computer asks you to verify it\u{2019}s you."
    );
    assert_eq!(
        apply_button(open, Check::Asks(2)),
        "Verify it\u{2019}s you to apply Open"
    );
}

#[test]
fn without_the_daemons_word_the_levels_a_setting_is_at_tell_its_direction() {
    let levels = decode_levels(&sample("safety-levels.reply.json")).unwrap();
    assert_eq!(check(&levels, SafetyLevel::Open), Check::Asks(2));
    assert_eq!(check(&levels, SafetyLevel::Careful), Check::None);
    // The two sample modules' settings are at no level, so Locked can't be
    // said to only tighten.
    assert_eq!(check(&levels, SafetyLevel::Locked), Check::MayAsk);
}

#[test]
fn the_first_card_says_the_level_or_the_closest() {
    let levels = balanced();
    assert_eq!(
        status(&levels),
        (
            "Balanced".to_owned(),
            "Your settings match this level.".to_owned()
        )
    );
    let mut custom = levels.clone();
    custom.matches = None;
    custom.nearest = Some(SafetyLevel::Careful);
    assert_eq!(
        status(&custom),
        (
            "Custom".to_owned(),
            "Your settings are closest to Careful. 2 of them differ from it.".to_owned()
        )
    );
    let question = decode_question(&sample("safety-question-defaults.reply.json")).unwrap();
    assert_eq!(
        aside(&custom, Some(&question), SafetyLevel::Careful),
        Some(CLOSEST)
    );
    assert_eq!(
        aside(&custom, Some(&question), SafetyLevel::Balanced),
        Some(THE_DEFAULT)
    );
    assert_eq!(
        aside(&levels, Some(&question), SafetyLevel::Balanced),
        Some(YOUR_LEVEL)
    );
    assert_eq!(aside(&levels, Some(&question), SafetyLevel::Open), None);
    assert_eq!(card_note(&levels, SafetyLevel::Balanced), None);
    assert_eq!(
        card_note(&levels, SafetyLevel::Locked).as_deref(),
        Some("Changes 8 settings here")
    );
}

#[test]
fn the_question_gives_the_default_and_what_never_changes_else_the_carried_words() {
    let question = decode_question(&sample("safety-question-defaults.reply.json")).unwrap();
    let never = never_changes(Some(&question));
    assert!(never[0].ends_with("always ask you to verify it's you."));
    let older = decode_question(&sample("safety-question.reply.json")).unwrap();
    assert_eq!(default_level(Some(&older)), SafetyLevel::Balanced);
    let carried = never_changes(Some(&older));
    assert_eq!(carried.len(), 7);
    assert!(carried[0].ends_with("always need your approval."));
}

#[test]
fn a_setting_reads_as_its_sentence_now() {
    let levels = balanced();
    let routine = levels
        .entries
        .iter()
        .find(|row| row.path == "/routine_actions")
        .unwrap();
    assert_eq!(
        now_words(routine),
        "Routine actions like renaming a Fonso ask only outside the Alfonso app"
    );
    let reports = levels
        .entries
        .iter()
        .find(|row| row.module_id == "sample-reports")
        .unwrap();
    assert_eq!(now_words(reports), "Off");
    let mut unset = reports.clone();
    unset.current = Value::Null;
    assert_eq!(now_words(&unset), "Not set");
    assert_eq!(by_module(&changes(&levels, SafetyLevel::Locked)).len(), 3);
}

#[test]
fn applying_a_level_applies_each_plan_in_order_then_reads_what_it_left() {
    let mut page = page(balanced());
    let id = press(&mut page, SafetyLevel::Locked);
    assert!(page.busy());
    assert_eq!(page.operation(), None, "a second press sends nothing");
    let plans = plans("plan-level-unstamped.json");
    let digests: Vec<String> = plans.iter().map(|plan| plan.digest.clone()).collect();
    assert_eq!(
        page.planned(id, Planned::Plans(plans)),
        [Request::Apply {
            press: id,
            digest: digests[0].clone()
        }]
    );
    assert!(!page.waiting(), "an unsealed plan applies without asking");
    assert_eq!(
        page.applied(id, &digests[0], Answer::Applied(0)),
        [Request::Apply {
            press: id,
            digest: digests[1].clone()
        }]
    );
    page.applied(id, &digests[1], Answer::Applied(0));
    assert_eq!(
        page.applied(id, &digests[2], Answer::Applied(0)),
        [Request::Shows {
            serial: 3,
            modules: vec![
                "daemon".into(),
                "sample-reports".into(),
                "sample-sync".into()
            ]
        }]
    );
    assert!(!page.busy());
    assert_eq!(page.undo(), None, "not before the touched modules are read");
    assert_eq!(page.begin_read(), Some(Request::Read { serial: 4 }));
}

fn show(module: &str, effective: Value) -> Show {
    decode_show(
        serde_json::json!({"op": "config.show", "module_id": module, "stamped": true,
            "base_generation": 3, "effective": effective, "sources": {}, "layers": []})
        .to_string()
        .as_bytes(),
    )
    .unwrap()
}

/// The touched modules as the sealed Locked plan leaves them.
fn left() -> BTreeMap<String, Show> {
    ["sample-reports", "sample-sync", "daemon"]
        .into_iter()
        .map(|module| {
            (
                module.to_owned(),
                show(module, serde_json::json!({"confirm": true})),
            )
        })
        .collect()
}

/// A page where the sealed Locked plan applied and Undo is on offer.
fn applied_sealed() -> Safety {
    let mut page = page(balanced());
    let id = press(&mut page, SafetyLevel::Locked);
    let plans = plans("plan-level-stamped.json");
    let digest = plans[0].digest.clone();
    page.planned(id, Planned::Plans(plans));
    assert!(page.waiting(), "a sealed plan that loosens may ask");
    let Some(Request::Shows { serial, modules }) =
        page.applied(id, &digest, Answer::Applied(0)).pop()
    else {
        panic!("no read of what the level left");
    };
    assert_eq!(modules, ["sample-reports", "sample-sync", "daemon"]);
    assert_eq!(page.shown(serial, Ok(left())), None);
    page
}

/// The modules a watch event asks to read again, and the read's serial.
fn reread(page: &mut Safety, module: Option<&str>) -> (u64, Vec<String>) {
    match page.settings_changed(module).pop() {
        Some(Request::Shows { serial, modules }) => (serial, modules),
        other => panic!("no read: {other:?}"),
    }
}

#[test]
fn undo_puts_back_each_setting_the_level_changed() {
    let mut page = applied_sealed();
    assert!(page.stamp(1_000));
    let undo = page.undo().unwrap();
    assert_eq!(undo.from, "Balanced");
    assert_eq!(undo.at, Some(1_000));
    assert_eq!(
        changed_from(undo.from, "just now"),
        "Changed from Balanced just now."
    );
    let operation = page.undo_operation().unwrap();
    assert_eq!(operation.kind, UNDO_KIND);
    assert_eq!(operation.choice, "Verify it\u{2019}s you to undo");
    assert!(
        operation
            .target
            .starts_with("undo:sample-reports/confirm-;")
    );
    let Some(Request::Shows { serial, modules }) = page.send_undo(&operation) else {
        panic!("no read of the bases");
    };
    assert_eq!(modules.len(), 3);
    assert_eq!(page.send_undo(&operation), None, "sent once");
    let Some(Request::UndoPlan {
        press,
        bases,
        edits,
    }) = page.shown(serial, Ok(left()))
    else {
        panic!("no plan");
    };
    assert_eq!(bases["daemon"], 3);
    assert_eq!(edits.len(), 8);
    assert!(
        edits
            .iter()
            .any(|edit| edit.module_id == "daemon" && edit.path == "/screen_reader_actions")
    );
    // Every setting the level changed came from the defaults, so Undo
    // takes the person's own value out again.
    assert!(edits.iter().all(|edit| {
        edit.action == EditAction::Remove && edit.layer == "user" && edit.project_id.is_none()
    }));
    let plan = plans("plan-level-stamped.json").remove(0);
    let digest = plan.digest.clone();
    assert_eq!(
        page.planned(press, Planned::Plans(vec![plan])),
        [Request::Apply {
            press,
            digest: digest.clone()
        }]
    );
    assert!(page.undo().unwrap().waiting);
    page.applied(press, &digest, Answer::Declined);
    assert_eq!(
        page.undo()
            .unwrap()
            .said
            .map(|said| said.words(&|id: &str| id.to_owned())),
        Some("Nothing changed. Verifying it\u{2019}s you didn\u{2019}t complete.".to_owned())
    );
    assert!(
        page.undo_operation().is_some(),
        "Undo again is a fresh press"
    );
}

#[test]
fn undo_sets_a_value_the_person_had_set_again() {
    let mut view = json("plan-level-stamped.json")["reply"]["plans"][0].clone();
    let field = &mut view["plan"]["changeset"]["fields"][0];
    field["old_source"] = Value::from("user");
    field["old"] = serde_json::json!({"kind": "value", "value": "ask"});
    let plan = decode_plan(
        serde_json::json!({"op": "config.plan_level", "view": view})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    let edits = reverse_edits(std::slice::from_ref(&plan)).unwrap();
    assert_eq!(edits[0].module_id, "sample-reports");
    assert_eq!(edits[0].action, EditAction::Set(Value::from("ask")));
    assert_eq!(edits[1].action, EditAction::Remove);
    // An old value Subconscious didn't show leaves nothing to put back.
    let mut hidden = plan;
    hidden.raw["plan"]["changeset"]["fields"][3]["old"] = serde_json::json!({"kind": "redacted"});
    assert_eq!(reverse_edits(&[hidden]), None);
}

#[test]
fn undo_goes_once_another_setting_changes() {
    let mut page = applied_sealed();
    // The level's own echo reads as the level left it: Undo stays.
    let (serial, modules) = reread(&mut page, Some("daemon"));
    assert_eq!(modules, ["daemon"]);
    page.shown(serial, Ok(left()));
    assert!(page.undo().is_some());
    // Another setting in a module the level touched changed.
    let (serial, _) = reread(&mut page, Some("daemon"));
    let mut changed = left();
    changed.insert(
        "daemon".into(),
        show("daemon", serde_json::json!({"confirm": false})),
    );
    page.shown(serial, Ok(changed));
    assert_eq!(page.undo(), None);
    assert_eq!(page.undo_operation(), None);
}

#[test]
fn a_change_in_a_module_the_level_didnt_touch_takes_undo_away() {
    let mut page = applied_sealed();
    assert!(page.settings_changed(Some("sample-reader")).is_empty());
    assert_eq!(page.undo(), None);
}

#[test]
fn a_read_that_fails_takes_undo_away() {
    let mut page = applied_sealed();
    let (serial, _) = reread(&mut page, None);
    page.shown(serial, Err("gone".into()));
    assert_eq!(page.undo(), None);
}

#[test]
fn a_change_between_the_level_and_its_read_is_caught() {
    let mut page = page(balanced());
    let id = press(&mut page, SafetyLevel::Locked);
    let plans = plans("plan-level-stamped.json");
    let digest = plans[0].digest.clone();
    page.planned(id, Planned::Plans(plans));
    let Some(Request::Shows { serial: kept, .. }) =
        page.applied(id, &digest, Answer::Applied(0)).pop()
    else {
        panic!("no read of what the level left");
    };
    let (early, _) = reread(&mut page, Some("daemon"));
    let mut changed = left();
    changed.insert(
        "daemon".into(),
        show("daemon", serde_json::json!({"confirm": false})),
    );
    page.shown(early, Ok(changed));
    page.shown(kept, Ok(left()));
    assert_eq!(page.undo(), None);
}

#[test]
fn undo_refused_for_a_changed_base_is_no_longer_available() {
    let mut page = applied_sealed();
    let operation = page.undo_operation().unwrap();
    let Some(Request::Shows { serial, .. }) = page.send_undo(&operation) else {
        panic!("no read of the bases");
    };
    let Some(Request::UndoPlan { press, .. }) = page.shown(serial, Ok(left())) else {
        panic!("no plan");
    };
    page.planned(press, Planned::Changed);
    assert_eq!(page.undo(), None);
    assert_eq!(page.said(), Some(&Said::Refused(UNDO_GONE.into())));
}

#[test]
fn plans_that_dont_make_the_listed_changes_apply_nothing() {
    let mut page = page(balanced());
    let id = press(&mut page, SafetyLevel::Locked);
    let mut plans = plans("plan-level-unstamped.json");
    plans.pop();
    let discards = page.planned(id, Planned::Plans(plans));
    assert_eq!(discards.len(), 2);
    assert!(
        discards
            .iter()
            .all(|request| matches!(request, Request::Discard(_)))
    );
    assert!(!page.busy());
    assert_eq!(page.said(), None);
    assert!(matches!(page.begin_read(), Some(Request::Read { .. })));
}

#[test]
fn a_plan_that_fails_after_others_applied_says_which_modules_changed() {
    let mut page = page(balanced());
    let id = press(&mut page, SafetyLevel::Locked);
    let plans = plans("plan-level-unstamped.json");
    let digests: Vec<String> = plans.iter().map(|plan| plan.digest.clone()).collect();
    page.planned(id, Planned::Plans(plans));
    page.applied(id, &digests[0], Answer::Applied(0));
    let discards = page.applied(id, &digests[1], Answer::Changed);
    assert_eq!(
        discards,
        [
            Request::Discard(digests[1].clone()),
            Request::Discard(digests[2].clone())
        ]
    );
    let name = |id: &str| match id {
        "daemon" => "Daemon".to_owned(),
        "sample-reports" => "Reports".to_owned(),
        _ => "Sync".to_owned(),
    };
    assert_eq!(
        page.said().unwrap().words(&name),
        "Daemon changed. Reports and Sync didn\u{2019}t: some settings changed while this was \
         applying. Apply Locked again to finish."
    );
    assert!(page.said().unwrap().fault());
    let declined = Said::Partly {
        level: SafetyLevel::Locked,
        changed: vec!["daemon".into()],
        unchanged: vec!["sample-reports".into()],
        why: Why::Declined,
    };
    assert_eq!(
        declined.words(&name),
        "Daemon changed. Reports didn\u{2019}t: verifying it\u{2019}s you didn\u{2019}t complete. \
         Apply Locked again to finish."
    );
}

#[test]
fn a_declined_check_changes_nothing() {
    let mut page = page(balanced());
    let id = press(&mut page, SafetyLevel::Open);
    let mut reply = json("plan-level-stamped.json")["reply"]["plans"][0].clone();
    let fields = vec![
        serde_json::json!({"apply":"live","module_id":"daemon","path":"/routine_actions",
            "new":{"kind":"value","value":"no_prompt"},"old":{"kind":"value","value":"app_only"},
            "new_source":"user","old_source":"default","project_id":null,"reasons":[]}),
        serde_json::json!({"apply":"live","module_id":"daemon","path":"/settings_changes",
            "new":{"kind":"value","value":"no_prompt"},"old":{"kind":"value","value":"prompt_loosening"},
            "new_source":"user","old_source":"default","project_id":null,"reasons":[]}),
    ];
    reply["plan"]["changeset"]["fields"] = Value::from(fields);
    let plan = decode_plan(
        serde_json::json!({"op": "config.plan_level", "view": reply})
            .to_string()
            .as_bytes(),
    )
    .unwrap();
    let digest = plan.digest.clone();
    assert_eq!(page.planned(id, Planned::Plans(vec![plan])).len(), 1);
    page.applied(id, &digest, Answer::Declined);
    assert_eq!(page.said(), Some(&Said::Declined));
    assert!(!page.said().unwrap().fault());
    assert_eq!(page.undo(), None);
    // Apply again is a fresh press.
    assert!(page.operation().is_some());
}

#[test]
fn a_press_authorizes_only_the_changes_it_was_shown() {
    let mut page = page(balanced());
    page.pick(SafetyLevel::Careful);
    let shown = page.operation().unwrap();
    assert_eq!(shown.kind, APPLY_KIND);
    assert_eq!(
        shown.target,
        "careful:daemon/confirm_update_undo=true;daemon/settings_changes=\"prompt_always\""
    );
    page.pick(SafetyLevel::Locked);
    assert_eq!(page.send_apply(&shown), None);
    assert!(!page.busy());
}

#[test]
fn the_page_opens_on_the_level_the_computer_is_at() {
    let mut page = page(balanced());
    assert_eq!(page.picked(), SafetyLevel::Balanced);
    assert_eq!(page.operation(), None, "nothing to change at its own level");
    page.pick(SafetyLevel::Open);
    assert_eq!(page.picked(), SafetyLevel::Open);
    page.enter();
    assert_eq!(page.picked(), SafetyLevel::Balanced);
}

#[test]
fn a_failed_read_keeps_the_levels_already_shown() {
    let mut page = page(balanced());
    page.recheck();
    let Some(Request::Read { serial }) = page.begin_read() else {
        panic!("a read");
    };
    page.read_answered(serial, Read::Failed("gone".into()), None);
    assert!(page.levels().is_some());
}

/// An apply with no proof that it stayed here may have been made. The page
/// must read the settings again, not say that it failed.
#[test]
fn an_apply_that_may_have_arrived_is_lost_and_one_that_never_left_failed() {
    let unproven = CallError::NotSent("the answer couldn’t be read".into());
    assert!(matches!(apply_answer(Err(&unproven)), Answer::Lost));
    let never = crate::wire::no_link();
    assert!(matches!(apply_answer(Err(&never)), Answer::Failed(_)));
}

#[test]
fn plans_that_leave_out_a_part_or_say_nothing_to_approve_apply_nothing() {
    let mut control = page(balanced());
    let control_id = press(&mut control, SafetyLevel::Locked);
    let sent = control.planned(
        control_id,
        Planned::Plans(plans("plan-level-unstamped.json")),
    );
    assert!(
        sent.iter()
            .any(|request| matches!(request, Request::Apply { .. }))
    );

    for kind in ["nothing_to_approve", "waiting_modules"] {
        let mut page = page(balanced());
        let id = press(&mut page, SafetyLevel::Locked);
        let mut plans = plans("plan-level-unstamped.json");
        if kind == "nothing_to_approve" {
            plans[0].nothing_to_approve = true;
        } else {
            plans[0].waiting_modules = vec![crate::wire::settings::WaitingModule {
                module_id: "occipital".into(),
                state: "off".into(),
                message: "Chat Views is off, so its changed settings wait until it runs again."
                    .into(),
            }]
            .into();
        }
        let discards = page.planned(id, Planned::Plans(plans));
        assert!(discards.len() > 1, "{kind}");
        assert!(
            discards
                .iter()
                .all(|request| matches!(request, Request::Discard(_))),
            "{kind}: nothing is applied, only discarded: {discards:?}"
        );
        assert!(!page.busy(), "{kind}");
    }
}

#[test]
fn an_undo_plan_that_leaves_out_a_part_or_says_nothing_to_approve_is_not_applied() {
    for kind in ["nothing_to_approve", "waiting_modules"] {
        let mut page = applied_sealed();
        let operation = page.undo_operation().unwrap();
        let Some(Request::Shows { serial, .. }) = page.send_undo(&operation) else {
            panic!("no read of the bases");
        };
        let Some(Request::UndoPlan { press, .. }) = page.shown(serial, Ok(left())) else {
            panic!("no plan");
        };
        let mut plan = plans("plan-level-stamped.json").remove(0);
        if kind == "nothing_to_approve" {
            plan.nothing_to_approve = true;
        } else {
            plan.waiting_modules = vec![crate::wire::settings::WaitingModule {
                module_id: "occipital".into(),
                state: "off".into(),
                message: "Chat Views is off, so its changed settings wait until it runs again."
                    .into(),
            }]
            .into();
        }
        let digest = plan.digest.clone();
        let next = page.planned(press, Planned::Plans(vec![plan]));
        assert_eq!(next, [Request::Discard(digest)], "{kind}");
        assert!(!page.busy(), "{kind}");
        assert!(
            page.undo().is_some_and(|view| view.said.is_some()),
            "{kind}"
        );
    }
}
