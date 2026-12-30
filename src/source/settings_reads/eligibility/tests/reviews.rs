use alfonso_core::panes::settings::{Page, review, search};
use alfonso_core::wire::settings::{DraftKey, EditAction, Level, Show, decode_schema};

use super::*;
use crate::source::settings_reads::{Driver, Request};

const REMOTE: &str = "/remote_exec/limit";
const LOCAL: &str = "/local_limit";

fn draft(play: &mut Play, module: &str, paths: &[&str]) -> DraftKey {
    let key = DraftKey::new(module, Level::User);
    let schema = json!({
        "module_id": module,
        "schema_digest": "settings-schema",
        "schema": {"properties": {
            "remote_exec": {"type": "object", "properties": {"limit": {"type": "integer"}}},
            "local_limit": {"type": "integer"},
        }}
    });
    play.data.settings.schemas.insert(
        module.into(),
        Ok(decode_schema(schema.to_string().as_bytes()).unwrap()),
    );
    let show = |through| -> Show {
        serde_json::from_value(json!({
            "module_id": module,
            "through": through,
            "base_generation": 1,
            "effective": {"remote_exec": {"limit": 1}, "local_limit": 2},
            "sources": {REMOTE: "default", LOCAL: "default"},
            "layers": [],
            "stamped": true,
        }))
        .unwrap()
    };
    Driver::sample_shows(&mut play.data, &key, show(None), show(Some("fleet")));
    for path in paths {
        assert!(
            play.data
                .settings
                .draft_forms(&key)
                .unwrap()
                .stage(path, EditAction::Set(json!(7)))
        );
    }
    let account = play.data.remote_builds.account_revision();
    play.data
        .settings
        .drafts
        .get_mut(&key)
        .unwrap()
        .bind_remote_builds(&key, account);
    key
}

fn plan(play: &mut Play, key: &DraftKey) -> Option<review::PlanId> {
    let mut driver = Driver {
        calls: Some(Vec::new()),
        ..Driver::default()
    };
    driver.plan_level(None, &mut play.data, key, FIRST);
    match driver.calls.unwrap().as_slice() {
        [] => None,
        [Request::LevelPlan { id, .. }] => Some(id.clone()),
        other => panic!("expected only a Settings review request, got {other:?}"),
    }
}

#[test]
fn same_account_renewal_keeps_a_review_but_replacement_retires_it() {
    let mut play = Play::ready();
    let proof = play.open();
    let key = draft(&mut play, "aft", &[REMOTE, LOCAL]);
    let original = play.data.settings.drafts[&key].clone();
    let review = plan(&mut play, &key).unwrap();
    let review_version = Shown::version(&play.data.settings_reads);

    play.tick(50);
    let renewal = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(renewal, positive(A, START + 50));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_eq!(play.proof(), Some(proof));
    assert_eq!(Driver::level_review(&play.data).unsent(), Some(&review));
    assert_eq!(Shown::version(&play.data.settings_reads), review_version);

    assert_eq!(play.frame(&[FIRST]), None);
    let replacement = play.frame(&[FIRST, SECOND]).unwrap();
    play.answer(replacement, positive(B, START + 50));
    assert_eq!(play.frame(&[FIRST, SECOND]), None);
    assert_ne!(play.proof().unwrap(), proof);
    assert!(
        Driver::level_review(&play.data).unsent().is_none(),
        "the replacement must retire the old account's unsent review"
    );
    assert_eq!(play.data.settings.drafts[&key], original);
    assert!(
        plan(&mut play, &key).is_none(),
        "the draft belongs to the old account"
    );
    play.data.settings.drafts.remove(&key);
    let key = draft(&mut play, "aft", &[REMOTE, LOCAL]);
    let fresh = plan(&mut play, &key).unwrap();
    assert_ne!(review, fresh);
    crate::source::settings_reads::take_level_plan(
        &mut play.data,
        &review,
        review::PlanAnswer::Refused("late answer".into()),
    );
    assert_eq!(Driver::level_review(&play.data).unsent(), Some(&fresh));
}

#[test]
fn watch_loss_retires_strict_visibility_but_not_an_unrelated_review() {
    let mut play = Play::ready();
    play.open();
    let _motor = draft(&mut play, "motor", &[LOCAL]);
    let aft = draft(&mut play, "aft", &[REMOTE, LOCAL]);
    let _prefrontal = draft(&mut play, "prefrontal", &[REMOTE]);
    let other = draft(&mut play, "other", &[REMOTE]);
    let other_plan = plan(&mut play, &other).unwrap();
    let review_version = Shown::version(&play.data.settings_reads);
    let aft_draft = play.data.settings.drafts[&aft].clone();
    let cached = [
        Page::Module("motor".into()),
        Page::Values("aft".into(), "/remote_exec".into()),
        Page::Values("prefrontal".into(), "/remote_exec".into()),
    ];
    let showed = strict_visibility(&play.data);
    assert!(
        cached
            .iter()
            .all(|page| showed.page_allowed(&play.data.settings, page))
    );

    let suspended = crate::source::module_catalog::tests::end_watch(&play.reports);
    suspended(&mut play.data);
    let reopening = play.publish();
    play.observe(reopening);
    assert!(play.frame(&[FIRST]).is_some());
    let hidden = strict_visibility(&play.data);
    for page in cached {
        let module = page.module().unwrap();
        assert_ne!(showed.cache_key(module), hidden.cache_key(module));
        assert!(!hidden.goal_allowed(&play.data.settings, &search::Goal::Page(page)));
    }
    assert_eq!(showed.cache_key("other"), hidden.cache_key("other"));
    assert_eq!(Driver::level_review(&play.data).unsent(), Some(&other_plan));
    assert_eq!(Shown::version(&play.data.settings_reads), review_version);
    assert_eq!(play.data.settings.drafts[&aft], aft_draft);
    assert!(hidden.draft_page_allowed(&play.data.settings, &aft));
    assert!(
        Shown::quiet(&mut play.data.settings_reads)
            .levels
            .review
            .cancel(&other_plan)
    );
    assert!(plan(&mut play, &aft).is_none());
}

#[test]
fn press_at_the_deadline_retires_a_review_before_the_wake_polls() {
    let mut play = Play::ready();
    play.open();
    let key = draft(&mut play, "motor", &[LOCAL]);
    assert!(plan(&mut play, &key).is_some());

    play.tick(500);
    assert!(expire_for_press(
        &mut play.data,
        START + VALID,
        play.clock.mono
    ));
    assert_eq!(play.proof(), None);
    assert!(Driver::level_review(&play.data).unsent().is_none());
    assert!(plan(&mut play, &key).is_none());
    assert!(play.data.settings.drafts.contains_key(&key));

    let renewal = play
        .frame(&[FIRST])
        .expect("one read after press-time expiry");
    play.answer(renewal, positive(A, START));
    assert_eq!(play.frame(&[FIRST]), None);
    assert_eq!(
        play.proof(),
        None,
        "no revival after the wall clock rolls back"
    );
    assert_eq!(play.requests, 2);
}
