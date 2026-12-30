//! Settings for building on a server show only with a fresh positive Remote
//! Builds answer for this computer: the Remote Builds module's page, and the
//! remote runs group of AFT and Prefrontal. Without one, Settings leaves
//! them out of its list, pages, search, keys and links, keeps every draft as
//! it was, and offers no way to review or apply a draft holding a change it
//! hides. The window keeps its page, which comes back with the answer.

use std::cell::Cell;
use std::rc::Rc;

use alfonso_core::gate::{Gate, Operation};
use alfonso_core::panes::settings::depth::Depth;
use alfonso_core::panes::settings::review::{PlanAnswer, PlanId};
use alfonso_core::panes::settings::search::{Control, Goal};
use alfonso_core::wire::settings::Schema;

use super::edits::{enter, type_over, wait_for};
use super::*;
use crate::source::settings_reads::{remote_builds_offline as offline, take_level_plan};
use crate::state::FIRST;

const MOTOR: &str = "motor";
/// An unrelated module whose catalog entry carries the Remote Builds title.
const TWIN: &str = "remote-builds-twin";
const AFT: &str = "aft";
const PREFRONTAL: &str = "prefrontal";
const TITLE: &str = "Remote Builds";
const POOL: &str = "/pool";
const REMOTE: &str = "/remote_exec/enabled";
const REMOTE_LIMIT: &str = "/remote_exec/limit";
const REMOTE_MODE: &str = "/remote_exec/mode";
/// A setting whose pointer only starts like the hidden group's.
const EXTRA: &str = "/remote_exec_extra";
const LOCAL: &str = "/local_limit";
const LOCAL_SWITCH: &str = "/local_switch";
const OTHER: Option<&str> = Some("remote-builds-other");
const START: i64 = 1_800_000_000_000;
const VALID: i64 = 660_000;
const ACCOUNT: &str = "00000000000000aa";
const REPLACEMENT: &str = "00000000000000bb";

/// A draft to hold: its name, the settings it changes and the text, if any,
/// typed into the hidden group's number that leaves a value to fix.
type Case<'a> = (&'a str, &'a [(&'a str, Value)], Option<&'a str>);

fn schema(module: &str, properties: Value) -> Schema {
    decode_schema(
        &serde_json::to_vec(&json!({
            "module_id": module, "schema_digest": format!("{module}-schema"),
            "schema": {"type": "object", "properties": properties}
        }))
        .unwrap(),
    )
    .unwrap()
}

fn remote_runs() -> Value {
    json!({"type": "object", "title": "Remote runs", "properties": {
        "enabled": {"type": "boolean", "title": "Allow remote runs", "default": false},
        "limit": {"type": "integer", "title": "Remote run limit", "default": 1},
        "mode": {"type": "string", "title": "Remote run mode", "oneOf": [
            {"const": "fast", "title": "Fast"}, {"const": "careful", "title": "Careful"}
        ], "default": "fast"}
    }})
}

/// The hidden group beside three settings that always show.
fn mixed(module: &str) -> Schema {
    schema(
        module,
        json!({
            "remote_exec": remote_runs(),
            "remote_exec_extra": {"type": "string", "title": "Runner words", "default": ""},
            "local_limit": {"type": "integer", "title": "Local limit", "default": 1},
            "local_switch": {"type": "boolean", "title": "Local switch", "default": false}
        }),
    )
}

fn pool(module: &str) -> Schema {
    schema(
        module,
        json!({"pool": {"type": "integer", "title": "Build pool", "default": 2}}),
    )
}

/// Window FIRST on `page`, with Remote Builds, its twin, AFT with the group
/// and two other settings, and Prefrontal with nothing but the group. No
/// catalog is observed yet, so no Remote Builds answer can come.
fn fleet(page: Page) -> Runtime<App> {
    let mut rt = window();
    rt.update(|s, _| {
        linked(s);
        sample::setup(s, page);
        let roster = s.data.settings.modules.as_mut().unwrap().as_mut().unwrap();
        for (id, name) in [(MOTOR, TITLE), (TWIN, TITLE), (PREFRONTAL, "Prefrontal")] {
            roster.modules.push(
                serde_json::from_value(json!({
                    "module_id": id, "display_name": name, "status": "adopted", "gated": true
                }))
                .unwrap(),
            );
        }
        let only_remote = schema(PREFRONTAL, json!({"remote_exec": remote_runs()}));
        for schema in [mixed(AFT), only_remote, pool(MOTOR), pool(TWIN)] {
            sample::install(s, sample::with_defaults(schema));
        }
        s.panes.settings.depth = Some(Depth::Expert);
        s.test_clock = Some(Rc::new(Cell::new(START)));
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    rt
}

fn reply(eligible: bool, account: &str, checked: i64) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "eligible": eligible, "account_ref": account,
        "checked_at_ms": checked, "valid_until_ms": checked + VALID
    }))
    .unwrap()
}

/// Answers the Remote Builds read a poll starts, once one is in flight, and
/// lets the windows draw the answer.
#[track_caller]
fn answer(rt: &mut Runtime<App>, reply: Vec<u8>) {
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let mut answered = false;
        rt.update(|s, _| answered = offline::answer(&mut s.data, &reply));
        if answered {
            break;
        }
        assert!(Instant::now() < until, "no Remote Builds read started");
        rt.frame(0.);
    }
    settle(rt, 3);
}

/// Observes the catalog and answers the read it starts with a positive.
#[track_caller]
fn grant(rt: &mut Runtime<App>) -> offline::Watch {
    let mut watch = None;
    rt.update(|s, _| watch = Some(offline::Watch::observe(&mut s.data)));
    answer(rt, reply(true, ACCOUNT, START));
    assert!(proof(rt).is_some(), "a fresh positive is held");
    watch.unwrap()
}

fn deny(rt: &mut Runtime<App>, watch: &offline::Watch) {
    rt.update(|s, _| {
        watch.end(&mut s.data);
        watch.relist(&mut s.data);
    });
    let now = clock(rt).get();
    answer(rt, reply(false, ACCOUNT, now));
}

fn proof(rt: &Runtime<App>) -> Option<u64> {
    rt.state.data.remote_builds.proof_revision()
}

fn clock(rt: &Runtime<App>) -> Rc<Cell<i64>> {
    rt.state.test_clock.clone().unwrap()
}

fn in_list(rt: &Runtime<App>, module: &str) -> bool {
    rect_of(
        rt,
        &nav_key(pane_id(&rt.state), &Page::Module(module.into())),
    )
    .is_some()
}

fn control(rt: &Runtime<App>, path: &str) -> bool {
    rect_of(rt, &fields::control_key(pane_id(&rt.state), path)).is_some()
}

/// Whether the page beside the list is Appearance & input's.
fn shows_appearance(rt: &Runtime<App>) -> bool {
    let theme = appearance::control_key(&rt.state, pane_id(&rt.state), Control::Theme);
    rect_of(rt, &theme).is_some()
}

fn said(rt: &Runtime<App>, key: &str) -> Option<String> {
    rt.elements()
        .iter()
        .find(|element| element.key.as_deref() == Some(key))
        .and_then(|element| element.text.clone())
}

fn disabled(rt: &Runtime<App>, key: &str) -> bool {
    rt.elements()
        .iter()
        .any(|element| element.key.as_deref() == Some(key) && !element.focusable)
}

fn draft(rt: &Runtime<App>, key: &DraftKey) -> Option<editing::Draft> {
    rt.state.data.settings.drafts.get(key).cloned()
}

fn plans(rt: &Runtime<App>) -> Vec<PlanId> {
    calls(rt)
        .iter()
        .filter_map(|call| match call {
            Request::LevelPlan { id, .. } => Some(id.clone()),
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

fn draft_key(module: &str) -> DraftKey {
    DraftKey::new(module, Level::User)
}

/// The press of a drawn control that sets `path` in `module`'s draft;
/// whether the draft took it.
fn set(rt: &mut Runtime<App>, module: &str, path: &str, value: Value) -> bool {
    let before = draft(rt, &draft_key(module));
    rt.update(move |s, _| stage(s, FIRST, &draft_key(module), path, EditAction::Set(value)));
    draft(rt, &draft_key(module)) != before
}

/// Without an observed catalog no read starts and nothing hidden shows: not
/// Remote Builds, not Prefrontal, whose only settings are the group, and
/// not AFT's group, though a setting whose name only starts like it and an
/// unrelated module with the same title stay. A positive shows all three
/// places without changing the schema as read.
#[test]
fn remote_builds_settings_show_only_with_a_fresh_positive_answer() {
    let mut rt = fleet(Page::Module(AFT.into()));
    wait_for(&mut rt, |rt| control(rt, LOCAL));
    let mut started = true;
    rt.update(|s, _| started = offline::answer(&mut s.data, &reply(true, ACCOUNT, START)));
    assert!(!started, "no observed catalog, no read");
    assert!(!in_list(&rt, MOTOR) && !in_list(&rt, PREFRONTAL));
    assert!(in_list(&rt, TWIN) && in_list(&rt, AFT));
    assert!(!control(&rt, REMOTE) && !has(&rt, "Remote runs"));
    assert!(control(&rt, EXTRA));
    let fields = rt.state.data.settings.schemas[AFT]
        .as_ref()
        .unwrap()
        .fields
        .clone();

    // A negative answer, though dated, is as hidden as none.
    let mut watch = None;
    rt.update(|s, _| watch = Some(offline::Watch::observe(&mut s.data)));
    let watch = watch.unwrap();
    answer(&mut rt, reply(false, ACCOUNT, START));
    assert_eq!(proof(&rt), None);
    assert!(!in_list(&rt, MOTOR) && !in_list(&rt, PREFRONTAL) && !control(&rt, REMOTE));

    rt.update(|s, _| {
        watch.end(&mut s.data);
        watch.relist(&mut s.data);
    });
    answer(&mut rt, reply(true, ACCOUNT, START));
    wait_for(&mut rt, |rt| control(rt, REMOTE));
    assert!(in_list(&rt, MOTOR) && in_list(&rt, PREFRONTAL) && in_list(&rt, TWIN));
    assert!(has(&rt, "Remote runs") && control(&rt, EXTRA) && control(&rt, LOCAL));
    assert_eq!(
        rt.state.data.settings.schemas[AFT].as_ref().unwrap().fields,
        fields
    );
}

/// AFT read with nothing but the group has no page without the answer, as
/// a schema with no settings has none: its page shows Appearance until the
/// answer comes, and then shows the group.
#[test]
fn an_aft_schema_of_only_the_group_shows_appearance_until_the_answer() {
    let mut rt = fleet(Page::Module(AFT.into()));
    rt.update(|s, _| {
        let only = schema(AFT, json!({"remote_exec": remote_runs()}));
        sample::install(s, sample::with_defaults(only));
    });
    wait_for(&mut rt, shows_appearance);
    assert!(!in_list(&rt, AFT));
    assert_eq!(views(&rt.state, FIRST).page, Page::Module(AFT.into()));
    grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, REMOTE));
    assert!(in_list(&rt, AFT) && !shows_appearance(&rt));
}

/// Losing the answer while a window shows Remote Builds' page with a draft
/// shows Appearance there, with no foot to discard or review the draft and
/// no row of its settings. The window keeps its page, another window stays
/// where it was, and the draft stays exactly as it was. The answer given
/// again brings the page back with its draft, and its Discard works.
#[test]
fn a_denial_shows_appearance_and_keeps_the_page_the_draft_and_other_windows() {
    let mut rt = fleet(Page::Module(MOTOR.into()));
    wait_for(&mut rt, shows_appearance);
    let watch = grant(&mut rt);
    rt.update(|s, _| s.open_test_window(OTHER.unwrap()));
    rt.set_window_key(OTHER);
    rt.update(|s, tx| {
        let pane = settings_pane(s, OTHER).expect("the other window shows Settings");
        go(s, pane, Page::Module(AFT.into()), tx);
    });
    rt.set_window_key(None);
    settle(&mut rt, 3);
    wait_for(&mut rt, |rt| control(rt, POOL));
    assert!(set(&mut rt, MOTOR, POOL, json!(5)));
    wait_for(&mut rt, |rt| rect_of(rt, review::DISCARD).is_some());
    let held = draft(&rt, &draft_key(MOTOR));

    deny(&mut rt, &watch);
    wait_for(&mut rt, shows_appearance);
    assert!(rect_of(&rt, review::DISCARD).is_none() && rect_of(&rt, review::REVIEW).is_none());
    assert!(!control(&rt, POOL) && !in_list(&rt, MOTOR));
    assert_eq!(views(&rt.state, FIRST).page, Page::Module(MOTOR.into()));
    assert_eq!(views(&rt.state, OTHER).page, Page::Module(AFT.into()));
    assert_eq!(draft(&rt, &draft_key(MOTOR)), held);
    rt.update(|s, _| assert!(!Driver::discard_draft(s, FIRST, &draft_key(MOTOR))));
    assert!(!set(&mut rt, MOTOR, POOL, json!(6)));

    rt.update(|s, _| watch.relist(&mut s.data));
    answer(&mut rt, reply(true, ACCOUNT, START));
    wait_for(&mut rt, |rt| rect_of(rt, review::DISCARD).is_some());
    assert!(control(&rt, POOL) && !shows_appearance(&rt));
    assert_eq!(draft(&rt, &draft_key(MOTOR)), held);
    enter(&mut rt, review::DISCARD);
    assert_eq!(draft(&rt, &draft_key(MOTOR)), None);
}

/// A Discard press made on a foot drawn before the answer was lost does
/// nothing once Appearance shows, and one drawn before the answer was lost
/// and given again does nothing either: the answer it was drawn with no
/// longer stands. Discard drawn with the answer held now works.
#[test]
fn a_queued_discard_does_nothing_on_appearance_or_in_another_account() {
    let mut rt = fleet(Page::Module(MOTOR.into()));
    let pane = pane_id(&rt.state);
    let watch = grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, POOL));
    assert!(set(&mut rt, MOTOR, POOL, json!(5)));
    wait_for(&mut rt, |rt| rect_of(rt, review::DISCARD).is_some());
    let held = draft(&rt, &draft_key(MOTOR));
    let press = |rt: &mut Runtime<App>, drawn: Option<u64>| {
        rt.update(|s, tx| {
            let owner = Driver::owner(s, tx.window_key());
            let discard = Driver::level_review(&s.data)
                .discard_press(&s.data.settings, &draft_key(MOTOR), owner)
                .expect("the draft stands");
            review::discard_drawn(s, pane, &discard, drawn, tx);
        });
        settle(rt, 3);
    };

    let drawn = drawn_account(&rt.state, MOTOR);
    deny(&mut rt, &watch);
    settle(&mut rt, 3);
    assert!(shows_appearance(&rt));
    press(&mut rt, drawn);
    assert_eq!(draft(&rt, &draft_key(MOTOR)), held);

    rt.update(|s, _| watch.relist(&mut s.data));
    answer(&mut rt, reply(true, REPLACEMENT, START));
    wait_for(&mut rt, |rt| rect_of(rt, review::DISCARD).is_some());
    let returned = drawn_account(&rt.state, MOTOR);
    assert!(returned.is_some() && returned != drawn);
    press(&mut rt, drawn);
    assert_eq!(
        draft(&rt, &draft_key(MOTOR)),
        held,
        "a press drawn with the earlier answer discards nothing"
    );
    enter(&mut rt, review::DISCARD);
    assert_eq!(draft(&rt, &draft_key(MOTOR)), None);
}

/// A draft holding a change the rule hides keeps that change, counts it on
/// the foot and offers Discard for all of it, but Review… doesn't act and
/// no plan is asked for, whether the draft holds only hidden changes, a
/// mix, or a hidden value still to fix. The foot names no hidden setting
/// and links to none. Discard takes the whole draft and no other.
#[test]
fn a_draft_with_a_hidden_change_keeps_its_count_and_discard_but_cannot_be_reviewed() {
    let cases: [Case<'_>; 3] = [
        ("hidden only", &[(REMOTE, json!(true))], None),
        ("mixed", &[(REMOTE, json!(true)), (LOCAL, json!(5))], None),
        ("to fix", &[(LOCAL, json!(5))], Some("abc")),
    ];
    for (case, edits, invalid) in cases {
        let mut rt = fleet(Page::Module(AFT.into()));
        let watch = grant(&mut rt);
        wait_for(&mut rt, |rt| control(rt, REMOTE));
        for (path, value) in edits {
            assert!(set(&mut rt, AFT, path, value.clone()), "{case}: {path}");
        }
        if let Some(text) = invalid {
            let field = fields::control_key(pane_id(&rt.state), REMOTE_LIMIT);
            type_over(&mut rt, &field, text);
            assert!(
                !draft(&rt, &draft_key(AFT)).unwrap().issues().is_empty(),
                "{case}"
            );
        }
        rt.update(|s, _| {
            let other = draft_key(sample::READER);
            let mut forms = s.data.settings.draft_forms(&other).unwrap();
            assert!(forms.stage("/limit", EditAction::Set(json!(4))));
        });
        let held = draft(&rt, &draft_key(AFT)).unwrap();
        let beside = draft(&rt, &draft_key(sample::READER));

        deny(&mut rt, &watch);
        wait_for(&mut rt, |rt| !control(rt, REMOTE));
        assert!(control(&rt, LOCAL), "{case}");
        let target = review::target(&rt.state, FIRST, &draft_key(AFT));
        assert_eq!(
            said(&rt, review::SUMMARY),
            Some(words::unsaved_at(held.held().len(), &target)),
            "{case}"
        );
        if invalid.is_some() {
            assert!(has(&rt, &words::fix_count(1)), "{case}");
            assert!(rect_of(&rt, "settings-fix-count").is_none(), "{case}");
        }
        assert!(!has(&rt, "Allow remote runs") && !has(&rt, "Remote run limit"));
        assert!(disabled(&rt, review::REVIEW), "{case}");
        assert!(!disabled(&rt, review::DISCARD), "{case}");
        rt.update(|s, _| Driver::review_level(s, FIRST, &draft_key(AFT)));
        settle(&mut rt, 3);
        assert!(plans(&rt).is_empty(), "{case}: nothing is planned");
        assert_eq!(draft(&rt, &draft_key(AFT)).as_ref(), Some(&held), "{case}");

        enter(&mut rt, review::DISCARD);
        assert_eq!(draft(&rt, &draft_key(AFT)), None, "{case}");
        assert_eq!(draft(&rt, &draft_key(sample::READER)), beside, "{case}");
    }
}

/// The review a window has open on a draft with a hidden change closes
/// when the answer is lost: no Apply shows, a press saved from its card
/// sends nothing, a late plan for it brings nothing back, and the draft
/// stays whole with its Discard.
#[test]
fn losing_the_answer_closes_an_unsent_review_and_its_apply() {
    let mut rt = fleet(Page::Module(AFT.into()));
    let watch = grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, REMOTE));
    assert!(set(&mut rt, AFT, REMOTE, json!(true)));
    assert!(set(&mut rt, AFT, LOCAL, json!(5)));
    let held = draft(&rt, &draft_key(AFT));
    enter(&mut rt, review::REVIEW);
    let [id] = plans(&rt).try_into().expect("one plan");
    let plan = sample::everywhere_plan(
        AFT,
        json!([
            sample::row(
                AFT,
                REMOTE,
                (json!(false), "default"),
                (json!(true), "user")
            ),
            sample::row(AFT, LOCAL, (json!(1), "default"), (json!(5), "user"))
        ]),
    );
    rt.update(|s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(plan.clone())));
    wait_for(&mut rt, |rt| {
        rect_of(rt, crate::dialog::settings_review::APPLY).is_some()
    });
    let (approve, operation): (PlanId, Operation) = {
        let s = &rt.state;
        let card = Driver::level_review(&s.data)
            .card(
                &s.data.settings,
                Driver::level_reads(&s.data),
                &draft_key(AFT),
                Driver::owner(s, FIRST),
            )
            .and_then(|card| card.approve)
            .expect("the card offers Apply");
        (card.plan, card.operation)
    };

    rt.update(|s, _| watch.end(&mut s.data));
    settle(&mut rt, 3);
    assert!(Driver::level_review(&rt.state.data).unsent().is_none());
    assert!(rect_of(&rt, crate::dialog::settings_review::APPLY).is_none());
    rt.update(move |s, tx| {
        Driver::approve_level(
            s,
            &approve,
            crate::dialog::settings_review::APPLY,
            operation,
            tx,
        );
    });
    rt.update(|s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(plan)));
    settle(&mut rt, 3);
    assert_eq!(applies(&rt), 0);
    assert!(rect_of(&rt, crate::dialog::settings_review::APPLY).is_none());
    assert_eq!(draft(&rt, &draft_key(AFT)), held);
    enter(&mut rt, review::DISCARD);
    assert_eq!(draft(&rt, &draft_key(AFT)), None);
}

/// A press that comes after the answer's deadline on the wall clock, before
/// any poll saw it, sends no Apply. A draft can still be edited because
/// the same account's rows remain in view.
#[test]
fn a_press_after_the_deadline_finds_the_answer_gone_before_any_poll() {
    let mut rt = fleet(Page::Module(AFT.into()));
    grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, REMOTE));
    assert!(set(&mut rt, AFT, REMOTE, json!(true)));
    enter(&mut rt, review::REVIEW);
    let [id] = plans(&rt).try_into().expect("one plan");
    let plan = sample::everywhere_plan(
        AFT,
        json!([sample::row(
            AFT,
            REMOTE,
            (json!(false), "default"),
            (json!(true), "user")
        )]),
    );
    rt.update(|s, _| take_level_plan(&mut s.data, &id, PlanAnswer::Plan(plan)));
    wait_for(&mut rt, |rt| {
        rect_of(rt, crate::dialog::settings_review::APPLY).is_some()
    });
    let (approve, operation): (PlanId, Operation) = {
        let s = &rt.state;
        let card = Driver::level_review(&s.data)
            .card(
                &s.data.settings,
                Driver::level_reads(&s.data),
                &draft_key(AFT),
                Driver::owner(s, FIRST),
            )
            .and_then(|card| card.approve)
            .expect("the card offers Apply");
        (card.plan, card.operation)
    };
    let wall = clock(&rt);
    rt.update(move |s, tx| {
        wall.set(START + VALID);
        Driver::approve_level(
            s,
            &approve,
            crate::dialog::settings_review::APPLY,
            operation,
            tx,
        );
    });
    assert_eq!(proof(&rt), None);
    settle(&mut rt, 3);
    assert_eq!(applies(&rt), 0);

    let mut rt = fleet(Page::Module(AFT.into()));
    grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, REMOTE));
    clock(&rt).set(START + VALID);
    settle(&mut rt, 3);
    assert_eq!(proof(&rt), None);
    assert!(set(&mut rt, AFT, REMOTE, json!(true)));
    assert!(set(&mut rt, AFT, LOCAL, json!(5)));
}

/// The same answer renewed by another window's visit keeps an unsent review
/// of a hidden change; an answer for another account retires it, keeping
/// the draft.
#[test]
fn a_replaced_account_retires_an_unsent_review_but_a_renewal_keeps_it() {
    let mut rt = fleet(Page::Module(AFT.into()));
    grant(&mut rt);
    let first = proof(&rt);
    wait_for(&mut rt, |rt| control(rt, REMOTE));
    assert!(set(&mut rt, AFT, REMOTE, json!(true)));
    enter(&mut rt, review::REVIEW);
    let [id] = plans(&rt).try_into().expect("one plan");
    let held = draft(&rt, &draft_key(AFT));

    clock(&rt).set(START + 50);
    rt.update(|s, _| s.open_test_window(OTHER.unwrap()));
    answer(&mut rt, reply(true, ACCOUNT, START + 50));
    assert_eq!(proof(&rt), first);
    assert_eq!(Driver::level_review(&rt.state.data).unsent(), Some(&id));

    rt.update(|s, _| s.open_test_window("remote-builds-third"));
    answer(&mut rt, reply(true, REPLACEMENT, START + 50));
    assert!(proof(&rt).is_some() && proof(&rt) != first);
    assert!(Driver::level_review(&rt.state.data).unsent().is_none());
    assert_eq!(draft(&rt, &draft_key(AFT)), held);
    assert!(
        control(&rt, REMOTE),
        "the new account's answer shows the group"
    );
}

/// Search finds no hidden setting or page, and a Return on a match taken
/// after the answer was lost opens nothing; Ctrl+Tab steps past the hidden
/// pages. An unrelated module with the same title is found and reached.
#[test]
fn search_and_keys_never_reach_a_hidden_setting() {
    let mut rt = fleet(Page::Appearance);
    let pane = pane_id(&rt.state);
    let goals = |rt: &mut Runtime<App>, words: &str| -> Vec<Goal> {
        rt.update(|s, _| views_mut(s, FIRST).search = words.into());
        settle(rt, 3);
        let window = rt.state.windows.id_of(FIRST);
        search_page::results(&rt.state, window)
            .map(|(results, _)| {
                results
                    .found
                    .iter()
                    .map(|found| found.goal.clone())
                    .collect()
            })
            .unwrap_or_default()
    };
    let remote = Goal::Setting {
        module: AFT.into(),
        path: REMOTE.into(),
    };
    let found = goals(&mut rt, "Allow remote runs");
    assert!(!found.contains(&remote), "{found:?}");
    let found = goals(&mut rt, "Build pool");
    assert!(found.iter().all(|goal| !matches!(goal,
        Goal::Setting { module, .. } | Goal::Page(Page::Module(module)) if module == MOTOR)));
    assert!(found.iter().any(|goal| matches!(goal,
        Goal::Setting { module, .. } if module == TWIN)));

    let watch = grant(&mut rt);
    let found = goals(&mut rt, "Allow remote runs");
    assert!(found.contains(&remote), "{found:?}");
    deny(&mut rt, &watch);
    rt.update(|s, tx| {
        views_mut(s, FIRST).anchor = Some(remote.anchor());
        search_page::enter(s, pane, tx);
    });
    settle(&mut rt, 3);
    assert_eq!(views(&rt.state, FIRST).page, Page::Appearance);
    assert!(!control(&rt, REMOTE));

    rt.update(|s, _| views_mut(s, FIRST).search.clear());
    settle(&mut rt, 3);
    let mut seen = Vec::new();
    for _ in 0..24 {
        rt.update(|s, tx| {
            let ev = KeyEvent {
                key: Key::Tab,
                mods: Mods {
                    ctrl: true,
                    ..Mods::default()
                },
            };
            assert!(page_tab(s, pane, &ev, tx));
        });
        settle(&mut rt, 2);
        seen.push(views(&rt.state, FIRST).page.clone());
    }
    assert!(seen.contains(&Page::Module(TWIN.into())));
    for hidden in [MOTOR, PREFRONTAL] {
        assert!(!seen.contains(&Page::Module(hidden.into())), "{seen:?}");
    }
}

/// A link, a command or a place kept in the window's history opens no page
/// the rule withholds now: a link and a command leave the window where it
/// is, and going back to a kept place shows Appearance until the answer
/// comes back.
#[test]
fn links_and_history_cannot_open_a_withheld_page() {
    let mut rt = fleet(Page::Module(AFT.into()));
    wait_for(&mut rt, |rt| control(rt, LOCAL));
    rt.update(|s, tx| {
        open(s, Page::Module(MOTOR.into()), tx);
        open_at(
            s,
            Page::Values(AFT.into(), "/remote_exec".into()),
            REMOTE,
            tx,
        );
    });
    settle(&mut rt, 3);
    assert_eq!(views(&rt.state, FIRST).page, Page::Module(AFT.into()));
    assert_eq!(views(&rt.state, FIRST).pending, None);

    let watch = grant(&mut rt);
    page(&mut rt, MOTOR);
    wait_for(&mut rt, |rt| control(rt, POOL));
    let mut kept = None;
    rt.update(|s, _| kept = places::place(s, FIRST));
    let kept = kept.unwrap();
    page(&mut rt, AFT);
    deny(&mut rt, &watch);
    rt.update(|s, tx| places::arrive(s, &kept, true, tx));
    wait_for(&mut rt, shows_appearance);
    assert!(!control(&rt, POOL));
    rt.update(|s, _| watch.relist(&mut s.data));
    answer(&mut rt, reply(true, ACCOUNT, START));
    wait_for(&mut rt, |rt| control(rt, POOL));
}

/// AFT's page with a positive answer drawn, and `edits` held in its draft.
fn granted(edits: &[(&str, Value)]) -> Runtime<App> {
    let mut rt = fleet(Page::Module(AFT.into()));
    grant(&mut rt);
    wait_for(&mut rt, |rt| control(rt, REMOTE));
    for (path, value) in edits {
        assert!(set(&mut rt, AFT, path, value.clone()), "{path}");
    }
    settle(&mut rt, 3);
    rt
}

/// Another window's visit asks again, and its answer is `account`'s,
/// checked after the one held: a renewal of the same answer for the same
/// account, else a replacement.
#[track_caller]
fn answer_again(rt: &mut Runtime<App>, account: &str) {
    let before = proof(rt);
    clock(rt).set(START + 50);
    rt.update(|s, _| s.open_test_window(OTHER.unwrap()));
    answer(rt, reply(true, account, START + 50));
    assert!(proof(rt).is_some());
    assert_eq!(
        proof(rt) == before,
        account == ACCOUNT,
        "renewed or replaced"
    );
}

/// The pointer goes down on the control drawn under `key`, the answer is
/// given again for `account` while it is held, and then it comes up.
#[track_caller]
fn hold_across(rt: &mut Runtime<App>, key: &str, account: &str) {
    let [x, y, w, h] = rect_of(rt, key).unwrap_or_else(|| panic!("{key} is drawn"));
    let (x, y) = (x + w / 2., y + h / 2.);
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    settle(rt, 2);
    answer_again(rt, account);
    rt.pointer_up(x, y);
    settle(rt, 3);
}

/// A pointer held down on a setting the rule can hide, or on the foot of a
/// module it touches, while another account's answer replaces the one it
/// was drawn with, does nothing when it comes up: no edit, no discard and
/// no plan. Across a renewal of the same answer the same press acts, a
/// fresh edit or discard after replacement acts, and a press held on a
/// setting the rule never hides acts across either.
#[test]
fn a_press_held_across_a_replaced_answer_does_nothing() {
    for account in [REPLACEMENT, ACCOUNT] {
        let renewed = account == ACCOUNT;
        let mut rt = granted(&[]);
        let switch = fields::control_key(pane_id(&rt.state), REMOTE);
        hold_across(&mut rt, &switch, account);
        let switched = draft(&rt, &draft_key(AFT)).is_some();
        assert_eq!(switched, renewed, "{account}: the switch");
        if !renewed {
            let at = rect_of(&rt, &switch).expect("the switch");
            click(&mut rt, at);
            settle(&mut rt, 3);
            assert!(draft(&rt, &draft_key(AFT)).is_some(), "a fresh press acts");
        }

        let mut rt = granted(&[(REMOTE, json!(true))]);
        wait_for(&mut rt, |rt| rect_of(rt, review::DISCARD).is_some());
        let held = draft(&rt, &draft_key(AFT));
        hold_across(&mut rt, review::DISCARD, account);
        assert_eq!(
            draft(&rt, &draft_key(AFT)).is_none(),
            renewed,
            "{account}: Discard"
        );
        if !renewed {
            assert_eq!(draft(&rt, &draft_key(AFT)), held);
            let at = rect_of(&rt, review::DISCARD).expect("Discard");
            click(&mut rt, at);
            settle(&mut rt, 3);
            assert_eq!(draft(&rt, &draft_key(AFT)), None, "a fresh press acts");
        }

        let mut rt = granted(&[(REMOTE, json!(true))]);
        wait_for(&mut rt, |rt| rect_of(rt, review::REVIEW).is_some());
        hold_across(&mut rt, review::REVIEW, account);
        assert_eq!(plans(&rt).len(), usize::from(renewed), "{account}: Review");
        if !renewed {
            let at = rect_of(&rt, review::REVIEW).expect("Review");
            click(&mut rt, at);
            settle(&mut rt, 3);
            assert!(
                plans(&rt).is_empty(),
                "the draft belongs to the old account"
            );
        }

        let mut rt = granted(&[]);
        let local = fields::control_key(pane_id(&rt.state), LOCAL_SWITCH);
        hold_across(&mut rt, &local, account);
        assert!(
            draft(&rt, &draft_key(AFT)).is_some(),
            "{account}: a setting the rule never hides is not held back"
        );
    }
}

/// A pick from a menu opened on a setting the rule can hide, and an edit
/// made later through a control drawn before, do nothing once another
/// account's answer replaced the one they were begun with, and act across
/// a renewal of the same answer.
#[test]
fn a_menu_or_an_edit_begun_with_a_replaced_answer_does_nothing() {
    for account in [REPLACEMENT, ACCOUNT] {
        let renewed = account == ACCOUNT;
        let mut rt = granted(&[]);
        let mode = fields::control_key(pane_id(&rt.state), REMOTE_MODE);
        enter(&mut rt, &mode);
        wait_for(&mut rt, |rt| rt.state.windows.first().menu.is_some());
        answer_again(&mut rt, account);
        assert!(
            rt.state.windows.first().menu.is_some(),
            "the menu stays open"
        );
        push(&mut rt, Key::Down);
        push(&mut rt, Key::Enter);
        let picked =
            draft(&rt, &draft_key(AFT)).and_then(|draft| draft.change_at(REMOTE_MODE).cloned());
        assert_eq!(picked.is_some(), renewed, "{account}: the menu");

        let mut rt = granted(&[]);
        let drawn = fields::target(&rt.state, &draft_key(AFT), REMOTE);
        answer_again(&mut rt, account);
        let mut staged = None;
        rt.update(|s, _| {
            staged = Some(act_stage(s, FIRST, &drawn, EditAction::Set(json!(true))));
        });
        assert_eq!(staged, Some(renewed), "{account}: an edit drawn before");
    }
}

/// A press on AFT's page, which shows the hidden group beside settings that
/// always show, looks once at the wall clock for the answer's deadline and
/// acts with what that look found. Here the clock moves on a millisecond
/// each time a press looks. A look a millisecond before the deadline stages
/// the hidden setting, and the answer is still held when the edit lands; a
/// look at the deadline finds the answer gone and stages nothing there. A
/// setting on the same page that always shows takes its edit either way.
#[test]
fn editing_on_a_mixed_page_is_independent_of_proof_expiry() {
    for (look, held) in [(START + VALID - 1, true), (START + VALID, false)] {
        let mut rt = granted(&[]);
        assert!(
            control(&rt, LOCAL),
            "the page shows settings beside the group"
        );
        clock(&rt).set(look);
        settle(&mut rt, 3);
        let hidden = set(&mut rt, AFT, REMOTE, json!(true));
        let kept = proof(&rt).is_some();
        let beside = set(&mut rt, AFT, LOCAL, json!(5));
        assert!(hidden, "{look}: the account's setting");
        assert_eq!(kept, held, "{look}: the live proof when the edit landed");
        assert!(beside, "{look}: a setting that always shows");
    }
}

const REMOTE_FEATURE: &str = "settings-feature-/remote_exec";
const LOCAL_FEATURE: &str = "settings-feature-/local";
const LOCAL_ENABLED: &str = "/local/enabled";

/// AFT with a feature on the hidden group and another on a group that
/// always shows, each recommending its own switch on.
fn featured() -> Schema {
    let mut remote = remote_runs();
    remote["x-ck-setup"] = json!({
        "feature": "remote", "order": 0, "recommended": {"/remote_exec/enabled": true}
    });
    schema(
        AFT,
        json!({
            "remote_exec": remote,
            "local": {"type": "object", "title": "Local runs", "x-ck-setup": {
                "feature": "local", "order": 1, "recommended": {"/local/enabled": true}
            }, "properties": {
                "enabled": {"type": "boolean", "title": "Allow local runs", "default": false}
            }}
        }),
    )
}

/// AFT's page of [`featured`] with a positive answer drawn.
fn featured_page() -> Runtime<App> {
    featured_page_watched().0
}

/// [`featured_page`], and the watch its answer came through.
fn featured_page_watched() -> (Runtime<App>, offline::Watch) {
    let mut rt = fleet(Page::Module(AFT.into()));
    rt.update(|s, _| sample::install(s, sample::with_defaults(featured())));
    let watch = grant(&mut rt);
    wait_for(&mut rt, |rt| {
        rect_of(rt, REMOTE_FEATURE).is_some() && rect_of(rt, LOCAL_FEATURE).is_some()
    });
    (rt, watch)
}

/// The control drawn under `key` holds the keyboard; another window's
/// visit asks again and its answer is `account`'s, checked after the one
/// held; Return comes before the window draws that answer, so the poll
/// takes the answer and Return then reaches the control as it was drawn
/// with the earlier one.
#[track_caller]
fn return_across(rt: &mut Runtime<App>, key: &str, account: &str) {
    super::edits::focus(rt, key);
    let before = proof(rt);
    clock(rt).set(START + 50);
    rt.update(|s, _| s.open_test_window(OTHER.unwrap()));
    let reply = reply(true, account, START + 50);
    let until = Instant::now() + Duration::from_secs(2);
    loop {
        let mut answered = false;
        rt.update(|s, _| answered = offline::answer(&mut s.data, &reply));
        if answered {
            break;
        }
        assert!(Instant::now() < until, "no Remote Builds read started");
        rt.frame(0.);
    }
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(rt, 3);
    assert!(proof(rt).is_some());
    assert_eq!(
        proof(rt) == before,
        account == ACCOUNT,
        "renewed or replaced"
    );
}

/// Return on the switch of a feature that turns on a setting the rule can
/// hide, reaching it after another account's answer replaced the one it
/// was drawn with, turns nothing on; a fresh Return on the switch drawn
/// with the new answer does. Across a renewal of the same answer the same
/// Return acts. A feature on a group the rule never hides, and a setting it
/// never hides, take Return across either. A hidden setting's own control
/// is held to its answer the same way.
#[test]
fn return_across_a_replaced_answer_turns_on_nothing_hidden() {
    let on = Some(EditAction::Set(json!(true)));
    for account in [REPLACEMENT, ACCOUNT] {
        let renewed = account == ACCOUNT;
        let mut rt = featured_page();
        return_across(&mut rt, REMOTE_FEATURE, account);
        assert_eq!(
            change_at(&rt, REMOTE),
            on.clone().filter(|_| renewed),
            "{account}: the hidden group's feature"
        );
        if !renewed {
            super::edits::enter(&mut rt, REMOTE_FEATURE);
            assert_eq!(change_at(&rt, REMOTE), on, "a fresh Return acts");
        }

        let mut rt = featured_page();
        return_across(&mut rt, LOCAL_FEATURE, account);
        assert_eq!(
            change_at(&rt, LOCAL_ENABLED),
            on,
            "{account}: a feature the rule never hides is not held back"
        );

        let mut rt = granted(&[]);
        let switch = fields::control_key(pane_id(&rt.state), REMOTE);
        return_across(&mut rt, &switch, account);
        assert_eq!(
            change_at(&rt, REMOTE).is_some(),
            renewed,
            "{account}: the hidden setting's own switch"
        );

        let mut rt = granted(&[]);
        let local = fields::control_key(pane_id(&rt.state), LOCAL_SWITCH);
        return_across(&mut rt, &local, account);
        assert!(
            change_at(&rt, LOCAL_SWITCH).is_some(),
            "{account}: a setting the rule never hides is not held back"
        );
    }
}

/// [`featured`]'s feature at `id`, as its switch is drawn.
fn feature(id: &str) -> features::GroupFeature {
    features::group_features(&featured().fields)
        .find(|feature| feature.id == id)
        .expect("the feature")
}

fn change_at(rt: &Runtime<App>, path: &str) -> Option<EditAction> {
    draft(rt, &draft_key(AFT)).and_then(|draft| draft.change_at(path).cloned())
}

/// A press of a feature's switch drawn, off, with the answer `drawn`.
fn press_drawn(rt: &mut Runtime<App>, id: &str, drawn: Option<u64>) {
    let feature = feature(id);
    rt.update(move |s, _| {
        crate::panes::settings::pages::press_feature_drawn(
            s,
            FIRST,
            &draft_key(AFT),
            &feature,
            false,
            drawn,
        );
    });
    settle(rt, 3);
}

/// The switch of a feature that turns on a setting the rule can hide, drawn
/// for one account turns nothing on in another account. Across a reread
/// or renewal of the same account its switch still acts. A feature on a group
/// the rule never hides acts across any of these.
#[test]
fn a_feature_switch_drawn_for_another_account_turns_on_nothing_hidden() {
    let on = Some(EditAction::Set(json!(true)));
    for case in ["replaced", "lost and given again", "renewed"] {
        let (mut rt, watch) = featured_page_watched();
        let drawn = drawn_account(&rt.state, AFT);
        match case {
            "replaced" => answer_again(&mut rt, REPLACEMENT),
            "renewed" => answer_again(&mut rt, ACCOUNT),
            _ => {
                rt.update(|s, _| watch.end(&mut s.data));
                settle(&mut rt, 3);
                rt.update(|s, _| watch.relist(&mut s.data));
                answer(&mut rt, reply(true, ACCOUNT, START));
            }
        }
        let same_account = case != "replaced";
        assert!(
            proof(&rt).is_some() && (drawn_account(&rt.state, AFT) == drawn) == same_account,
            "{case}"
        );
        wait_for(&mut rt, |rt| rect_of(rt, REMOTE_FEATURE).is_some());

        press_drawn(&mut rt, "/remote_exec", drawn);
        assert_eq!(
            change_at(&rt, REMOTE),
            on.clone().filter(|_| same_account),
            "{case}: the hidden group's feature"
        );
        press_drawn(&mut rt, "/local", drawn);
        assert_eq!(
            change_at(&rt, LOCAL_ENABLED),
            on,
            "{case}: a feature the rule never hides is not held back"
        );
        if !same_account {
            let now = drawn_account(&rt.state, AFT);
            press_drawn(&mut rt, "/remote_exec", now);
            assert_eq!(
                change_at(&rt, REMOTE),
                on,
                "{case}: a switch drawn now acts"
            );
        }
    }
}

/// In the window that takes another account's answer itself, Return queued
/// before the window draws that answer changes nothing at all in the draft,
/// on the hidden group's feature switch or on its own switch, and the
/// Settings pane, not another control, holds the keyboard afterwards.
#[test]
fn return_in_the_frame_that_takes_another_answer_leaves_the_keyboard_on_the_pane() {
    for featured in [true, false] {
        let mut rt = if featured {
            featured_page()
        } else {
            granted(&[])
        };
        let pane = pane_id(&rt.state);
        let switch = if featured {
            REMOTE_FEATURE.to_owned()
        } else {
            fields::control_key(pane, REMOTE)
        };
        return_across(&mut rt, &switch, REPLACEMENT);
        assert_eq!(
            draft(&rt, &draft_key(AFT)),
            None,
            "{switch}: nothing changes"
        );
        let holder = crate::holder::pane_key(pane);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.focused && e.key.as_deref() == Some(holder.as_str())),
            "{switch}: the pane holds the keyboard"
        );
    }
}

/// A pointer held down on the switch of a feature that turns on a setting
/// the rule can hide, while another account's answer replaces the one it
/// was drawn with, turns nothing on when it comes up; across a renewal of
/// the same answer it does. A pointer held on the switch of a feature the
/// rule never hides turns it on across either. Nothing acts while the
/// pointer is only down.
#[test]
fn a_pointer_held_on_a_feature_switch_across_a_replaced_answer_turns_on_nothing_hidden() {
    let on = Some(EditAction::Set(json!(true)));
    for account in [REPLACEMENT, ACCOUNT] {
        let renewed = account == ACCOUNT;
        for (switch, path, bound) in [
            (REMOTE_FEATURE, REMOTE, true),
            (LOCAL_FEATURE, LOCAL_ENABLED, false),
        ] {
            let mut rt = featured_page();
            let [x, y, w, h] = rect_of(&rt, switch).expect("the switch is drawn");
            let (x, y) = (x + w / 2., y + h / 2.);
            rt.pointer_move(x, y);
            rt.pointer_down(x, y);
            settle(&mut rt, 2);
            assert_eq!(
                draft(&rt, &draft_key(AFT)),
                None,
                "{account}, {switch}: nothing acts while the pointer is down"
            );
            answer_again(&mut rt, account);
            rt.pointer_up(x, y);
            settle(&mut rt, 3);
            assert_eq!(
                change_at(&rt, path),
                on.clone().filter(|_| renewed || !bound),
                "{account}, {switch}: the pointer comes up"
            );
        }
    }
}
