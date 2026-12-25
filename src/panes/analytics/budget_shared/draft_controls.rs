use super::*;
use crate::panes::settings::{SpendingPicture, spending_scene};
use crate::screen_tests::{settle, window_of};
use alfonso_core::wire::settings::{decode_schema, decode_show};
use serde_json::{Value, json};

const OVERALL: Scope = Scope::Overall;

fn show_shared(s: &mut App, window: WindowId) -> u64 {
    let pane = super::super::budget_edit::pane_of(s, window).unwrap();
    s.windows
        .get_mut(window)
        .panes
        .budgets
        .shared
        .picked
        .insert(pane, true);
    pane
}

pub(super) fn install_pair(s: &mut App) {
    let period = json!({"type":"number", "minimum":0, "maximum":1000000,
        "x-ck-layers":["user"], "x-ck-required":false, "x-ck-fleet":true});
    let row = json!({"type":"object", "properties":{"day_usd":period,"month_usd":period}});
    let schema = decode_schema(
        json!({"module_id":limits::MODULE,"schema_digest":"test", "schema":{
            "type":"object", "properties":{"spend_limits":{"type":"object","properties":{
                "overall":row, "alfonso_default":row
            }}}
        }})
        .to_string()
        .as_bytes(),
    )
    .unwrap();
    let sample = |source: &str| {
        let mut doc: Value = serde_json::from_str(source).unwrap();
        doc["reply"]["module_id"] = json!(limits::MODULE);
        // The scene already holds generation 1; supply a newer pair.
        doc["reply"]["base_generation"] = json!(2);
        decode_show(doc["reply"].to_string().as_bytes()).unwrap()
    };
    let pair = ShowPair {
        shown: sample(include_str!(
            "../../../../fixtures/config-settings-v1/fleet-split-h-day-here-show.json"
        )),
        above: sample(include_str!(
            "../../../../fixtures/config-settings-v1/fleet-split-h-day-here-show-through-fleet.json"
        )),
    };
    shared::install_control_pair(&mut s.data, &limits::key(), schema, pair);
    assert_eq!(initial_scope(s), Some(false));
}

fn type_day(s: &mut App, amount: &str) {
    s.data
        .budget_shared
        .rows
        .get_mut(&OVERALL)
        .unwrap()
        .form
        .as_mut()
        .unwrap()
        .text[0] = amount.into();
}

#[test]
fn shared_budget_race_publication_of_an_old_revision_keeps_the_newer_edit() {
    control(|s, window, pane, tx| {
        let first = s.data.budget_shared.rows[&OVERALL].revision;
        done(s, window, pane, &OVERALL, first, tx);
        edit(s, window, pane, &OVERALL, EditTarget::Held(first), tx);
        type_day(s, "25");
        let newer = s.data.budget_shared.rows[&OVERALL].revision;
        done(s, window, pane, &OVERALL, newer, tx);
        assert!(newer > first);

        let owner = Owner {
            window,
            pane,
            opening: 1,
        };
        published(s, owner, first);
        let pending = s.data.budget_shared.rows[&OVERALL].reviewable().unwrap();
        assert_eq!(pending.review_draft().revision, newer);
        assert_eq!(pending.change(), Change::Set(2_500));

        published(s, owner, newer);
        assert!(!s.data.budget_shared.rows.contains_key(&OVERALL));
    });
}

fn control(test: impl FnOnce(&mut App, WindowId, u64, &mut Tx)) {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, tx| {
        spending_scene(s, SpendingPicture::Set);
        install_pair(s);
        let window = s.windows.first_id();
        let pane = show_shared(s, window);
        edit(s, window, pane, &OVERALL, EditTarget::Empty(None), tx);
        type_day(s, "17.42");
        test(s, window, pane, tx);
    });
}

#[test]
fn shared_budget_queued_edit_cannot_erase_the_new_editors_text() {
    control(|s, window, pane, tx| {
        let revision = s.data.budget_shared.rows[&OVERALL].revision;
        edit(s, window, pane, &OVERALL, EditTarget::Empty(None), tx);
        let draft = &s.data.budget_shared.rows[&OVERALL];
        assert_eq!(
            draft.form.as_ref().unwrap().text[0],
            "17.42",
            "a queued Edit replaced unfinished input"
        );
        assert_eq!(draft.revision, revision);
        edit(s, window, pane, &OVERALL, EditTarget::Held(revision), tx);
        assert_eq!(
            s.data.budget_shared.rows[&OVERALL]
                .form
                .as_ref()
                .unwrap()
                .text[0],
            "17.42"
        );
        done(s, window, pane, &OVERALL, revision, tx);
        assert_eq!(
            s.data.budget_shared.rows[&OVERALL]
                .reviewable()
                .unwrap()
                .change(),
            Change::Set(1742)
        );
    });
}

#[test]
fn shared_budget_reopened_fields_do_not_offer_an_old_comparison_for_review() {
    control(|s, window, pane, tx| {
        let stage = s.data.budget_shared.rows[&OVERALL].revision;
        done(s, window, pane, &OVERALL, stage, tx);
        assert!(foot(s, window, pane).is_some());
        edit(s, window, pane, &OVERALL, EditTarget::Held(stage), tx);
        type_day(s, "25");
        let form = s.data.budget_shared.rows[&OVERALL].revision;
        assert!(
            foot(s, window, pane).is_none(),
            "the previous Review and Discard are still offered behind unfinished edits"
        );
        for revision in [stage, form] {
            discard(s, window, pane, &OVERALL, revision, tx);
            review(s, window, pane, &OVERALL, revision, tx);
        }
        shortcut(s, window, pane, tx);
        assert!(s.windows.get(window).dialog.is_none());
        assert_eq!(
            s.data.budget_shared.rows[&OVERALL]
                .form
                .as_ref()
                .unwrap()
                .text[0],
            "25"
        );

        assert!(escape(s, window, pane, &OVERALL, form, tx));
        let draft = &s.data.budget_shared.rows[&OVERALL];
        assert_eq!(draft.reviewable().unwrap().review_draft().revision, stage);
        assert_eq!(draft.reviewable().unwrap().change(), Change::Set(1742));
        assert!(foot(s, window, pane).is_some());
        assert!(
            !escape(s, window, pane, &OVERALL, form, tx),
            "an old field callback must not dismiss the restored draft"
        );
        discard(s, window, pane, &OVERALL, stage, tx);
        review(s, window, pane, &OVERALL, stage, tx);
        assert!(s.windows.get(window).dialog.is_none());
        shortcut(s, window, pane, tx);
        assert!(
            matches!(&*s.windows.get(window).dialog, Some(Dialog::Budget(opened)) if matches!(&**opened, Opened::Shared(_)))
        );
    });
}

#[test]
fn shared_budget_cancelled_empty_row_retires_its_old_edit_callback() {
    control(|s, window, pane, tx| {
        let revision = s.data.budget_shared.rows[&OVERALL].revision;
        assert!(escape(s, window, pane, &OVERALL, revision, tx));
        assert!(!s.data.budget_shared.rows.contains_key(&OVERALL));
        edit(s, window, pane, &OVERALL, EditTarget::Empty(None), tx);
        assert!(
            !s.data.budget_shared.rows.contains_key(&OVERALL),
            "an old Edit on an empty row reopened a cancelled editor"
        );
        let displayed = s.data.budget_shared.edit_target(&OVERALL);
        edit(s, window, pane, &OVERALL, displayed, tx);
        assert!(s.data.budget_shared.rows[&OVERALL].revision > revision);
        assert!(s.data.budget_shared.rows[&OVERALL].form.is_some());
    });
}

#[test]
fn shared_budget_newly_staged_amount_retires_previous_draft_controls() {
    control(|s, window, pane, tx| {
        let first = s.data.budget_shared.rows[&OVERALL].revision;
        done(s, window, pane, &OVERALL, first, tx);
        edit(s, window, pane, &OVERALL, EditTarget::Held(first), tx);
        let second = s.data.budget_shared.rows[&OVERALL].revision;
        type_day(s, "25");
        done(s, window, pane, &OVERALL, second, tx);
        edit(s, window, pane, &OVERALL, EditTarget::Held(first), tx);
        discard(s, window, pane, &OVERALL, first, tx);
        review(s, window, pane, &OVERALL, first, tx);
        assert!(s.windows.get(window).dialog.is_none());
        let draft = &s.data.budget_shared.rows[&OVERALL];
        assert_eq!(draft.revision, second);
        assert_eq!(draft.reviewable().unwrap().change(), Change::Set(2500));
        assert!(foot(s, window, pane).is_some());
        discard(s, window, pane, &OVERALL, second, tx);
        assert!(foot(s, window, pane).is_none());
    });
}

#[test]
fn shared_budget_a_second_window_cannot_change_or_review_the_owners_edit() {
    let mut rt = window_of((1440., 900.));
    rt.update(|s, _| spending_scene(s, SpendingPicture::Set));
    settle(&mut rt, 2);
    crate::windows::let_tests_open_windows();
    rt.update(crate::windows::new_window);
    settle(&mut rt, 2);
    let second_key = rt.shared_window_keys()[0].to_owned();
    rt.with_window(&second_key, |window| {
        window.update(|s, tx| s.open_view("Analytics", tx))
    })
    .unwrap();
    rt.update(|s, tx| {
        install_pair(s);
        let first = s.windows.first_id();
        let pane = show_shared(s, first);
        edit(s, first, pane, &OVERALL, EditTarget::Empty(None), tx);
        type_day(s, "17.42");
    });
    rt.with_window(&second_key, |window| {
        window.update(|s, tx| {
            let first = s.windows.first_id();
            let first_pane = super::super::budget_edit::pane_of(s, first).unwrap();
            let second = s.windows.id_of(tx.window_key());
            let second_pane = show_shared(s, second);
            let revision = s.data.budget_shared.rows[&OVERALL].revision;
            edit(
                s,
                second,
                second_pane,
                &OVERALL,
                EditTarget::Held(revision),
                tx,
            );
            assert!(!escape(s, first, first_pane, &OVERALL, revision, tx));
            done(s, first, first_pane, &OVERALL, revision, tx);
            assert_eq!(
                s.data.budget_shared.rows[&OVERALL]
                    .form
                    .as_ref()
                    .unwrap()
                    .text[0],
                "17.42"
            );
            assert!(foot(s, second, second_pane).is_none());
        });
    })
    .unwrap();
    rt.update(|s, tx| {
        let first = s.windows.first_id();
        let pane = super::super::budget_edit::pane_of(s, first).unwrap();
        let revision = s.data.budget_shared.rows[&OVERALL].revision;
        done(s, first, pane, &OVERALL, revision, tx);
    });
    rt.with_window(&second_key, |window| {
        window.update(|s, tx| {
            let first = s.windows.first_id();
            let first_pane = super::super::budget_edit::pane_of(s, first).unwrap();
            let second = s.windows.id_of(tx.window_key());
            let second_pane = super::super::budget_edit::pane_of(s, second).unwrap();
            let revision = s.data.budget_shared.rows[&OVERALL].revision;
            discard(s, second, second_pane, &OVERALL, revision, tx);
            discard(s, first, first_pane, &OVERALL, revision, tx);
            review(s, second, second_pane, &OVERALL, revision, tx);
            review(s, first, first_pane, &OVERALL, revision, tx);
            shortcut(s, second, second_pane, tx);
            assert!(s.windows.get(first).dialog.is_none());
            assert!(s.windows.get(second).dialog.is_none());
            let draft = &s.data.budget_shared.rows[&OVERALL];
            assert_eq!(draft.window, first);
            assert_eq!(draft.reviewable().unwrap().change(), Change::Set(1742));
        });
    })
    .unwrap();
}
