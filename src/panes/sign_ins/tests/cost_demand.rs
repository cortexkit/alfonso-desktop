use alfonso_core::model::Source;
use alfonso_core::sign_ins::cost::BalanceState;
use alfonso_core::sign_ins::state::ReadKind;
use alfonso_core::sign_ins::uses::{Listing, Section};
use rune::{Key, TextEdit};
use serde_json::json;

use super::super::route::{self, Arrival};
use super::super::{actions, scenes, secrets};
use super::cost_transport::{
    KEY, STATUS, allowance, answer_status, balance, bytes, expand_row, failed_call, issue_list,
    list, listed_key, listed_key_as, open, tick, transport, windows,
};
use super::{key, rect_of, row_key, text};
use crate::dialog::Dialog;
use crate::instance::Run;
use crate::screen_tests::{click, window_draws::in_window};
use crate::shown::Shown;
use crate::state::App;
use crate::views::place_key;

fn assert_no_cost(s: &mut App) {
    assert_eq!(balance(s), &BalanceState::Pending);
    assert!(transport(s).requests.is_empty());
}

fn catalog_name(name: &str) -> Vec<u8> {
    bytes(json!({"result":{"models":{"one":{"provider.name":name}}}}))
}

fn answer_catalog_name(s: &mut App, name: &str) {
    let read = transport(s).take_read(ReadKind::ProviderName("openai".into()));
    transport(s).enqueue(Arrival::Read(read, Ok(catalog_name(name))));
}

#[test]
fn an_expanded_key_without_an_allowance_stays_idle_without_rebuilding() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        let mut row = listed_key();
        row.as_object_mut().unwrap().remove("charge_allowance");
        expand_row(s, tx, row);
        assert_no_cost(s);
        let version = Shown::version(&s.panes.sign_ins);
        let effects = transport(s).effect_count();
        let wakes = transport(s).wakes.len();
        for _ in 0..4 {
            assert!(!route::poll(s, tx));
            assert_no_cost(s);
            assert_eq!(Shown::version(&s.panes.sign_ins), version);
            assert_eq!(transport(s).effect_count(), effects);
            assert_eq!(transport(s).wakes.len(), wakes);
        }
    });
}

#[test]
fn remote_conflicted_and_damaged_expanded_keys_start_no_cost_reads() {
    for case in ["remote", "conflicted", "damaged"] {
        let (mut rt, _) = windows();
        rt.update(|s, tx| {
            let mut row = listed_key();
            match case {
                "remote" => row["home_computer"] = json!("another-computer"),
                "conflicted" => row["sync_conflict"] = json!({"candidates": []}),
                "damaged" => row["status"]["state"] = json!("damaged"),
                _ => unreachable!(),
            }
            expand_row(s, tx, row);
            assert!(
                s.panes
                    .sign_ins
                    .vault
                    .rows()
                    .is_some_and(|rows| rows.len() == 1)
            );
            assert_no_cost(s);
            for _ in 0..2 {
                assert!(!route::poll(s, tx));
                assert_no_cost(s);
            }
        });
    }
}

#[test]
fn a_duplicate_recorded_key_has_two_vault_rows_but_no_balance_read() {
    let (mut control, _) = windows();
    control.update(|s, tx| {
        open(s, tx);
        transport(s).take_request("spend.limits.status", json!({}));
    });

    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        let row = listed_key();
        list(s, vec![row.clone(), row]);
        route::poll(s, tx);
        assert_eq!(
            s.panes
                .sign_ins
                .vault
                .rows()
                .unwrap()
                .iter()
                .filter(|row| row.id == KEY)
                .count(),
            2
        );
        assert!(s.panes.sign_ins.vault.open_row(KEY));
        route::poll(s, tx);
        assert_no_cost(s);
    });
}

#[test]
fn a_look_only_window_starts_no_cost_reads() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        for window in s.windows.iter_mut() {
            window.gate.look_only();
        }
        open(s, tx);
        assert_no_cost(s);
    });
}

#[test]
fn a_sample_fleet_starts_no_cost_reads() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        s.model.source = Source::Sample;
        open(s, tx);
        assert_no_cost(s);
    });
}

#[test]
fn a_sample_run_starts_no_cost_reads() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        transport(s).run = Run::classify(true, false, false, true, false);
        open(s, tx);
        assert_no_cost(s);
    });
}

#[test]
fn picture_drawing_starts_no_cost_reads() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        transport(s).run = Run::classify(false, false, false, true, false).with_pictures(true);
        open(s, tx);
        assert_no_cost(s);
    });
}

#[test]
fn a_look_only_run_starts_no_cost_reads() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        transport(s).run = Run::classify(false, true, false, true, false);
        open(s, tx);
        assert_no_cost(s);
    });
}

#[test]
fn a_preview_starts_no_cost_reads() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        s.panes.sign_ins.preview = Some(scenes::Preview::Rest);
        assert!(s.panes.sign_ins.vault.open_row(KEY));
        route::poll(s, tx);
        assert_no_cost(s);
    });
}

#[test]
fn hiding_the_page_before_the_expansion_poll_sends_nothing() {
    let (mut rt, b) = windows();
    rt.update(|s, tx| {
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        assert!(s.panes.sign_ins.vault.open_row(KEY));
        for id in s.windows.ids() {
            s.show_view_in(id, place_key("Fleet"));
        }
        route::poll(s, tx);
        assert!(!route::is_open(s));
        assert_no_cost(s);
    });
    in_window(&mut rt, &b, |s, tx| {
        route::poll(s, tx);
        assert_no_cost(s);
    });
}

#[test]
fn selecting_secrets_before_the_expansion_poll_sends_nothing() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        assert!(s.panes.sign_ins.vault.open_row(KEY));
        secrets::select(s, true, tx);
        route::poll(s, tx);
        assert!(s.panes.sign_ins.secrets.selected);
        assert_no_cost(s);
    });
}

#[test]
fn another_window_a_dialog_and_minimizing_do_not_duplicate_or_cancel_demand() {
    let (mut rt, b) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        answer_status(s, tx);
        let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(request.answer(Ok(bytes(allowance()))));
        route::poll(s, tx);
    });
    in_window(&mut rt, &b, |s, tx| {
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        s.open_dialog(tx.window_key(), Dialog::AddServer(Box::default()));
        s.windows.get_mut(tx.window_key()).on_screen = false;
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        tick(s, 30., 30_000);
        assert!(!route::poll(s, tx));
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn real_input_expands_filters_and_restores_with_the_same_frame_poll() {
    let (mut rt, _) = windows();
    rt.update(|s, _| list(s, vec![listed_key()]));
    rt.frame(0.);
    let disclosure = format!("{}-disclose", row_key(1, Section::AiModels, KEY));
    let rect = rect_of(&rt, &disclosure).expect("the recorded key is drawn");
    click(&mut rt, rect);
    assert_eq!(rt.state.panes.sign_ins.vault.opened_row(), Some(KEY));
    let old = transport(&mut rt.state).take_request("spend.limits.status", json!({}));

    key(&mut rt, Key::Text("/".into()));
    for letter in "Zinnia".chars() {
        text(&mut rt, &letter.to_string());
    }
    assert_eq!(rt.state.panes.sign_ins.search.text, "Zinnia");
    assert!(transport(&mut rt.state).requests.is_empty());
    assert!(old.answer(Ok(STATUS.to_vec())));
    rt.frame(0.);
    assert!(
        transport(&mut rt.state).requests.is_empty(),
        "the hidden row's old status started no allowance"
    );

    key(&mut rt, Key::Escape);
    assert_eq!(rt.state.panes.sign_ins.search.text, "");
    transport(&mut rt.state).take_request("spend.limits.status", json!({}));
}

#[test]
fn collapse_and_restore_reject_the_old_status() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        let old = transport(s).take_request("spend.limits.status", json!({}));
        let at = actions::opened(&s.panes.sign_ins).unwrap();
        let row = s.panes.sign_ins.vault.row_key(KEY).unwrap();
        actions::disclose(s, 1, &at, &row, tx);
        assert!(s.panes.sign_ins.vault.opened_row().is_none());
        route::poll(s, tx);
        assert!(s.panes.sign_ins.vault.open_row(KEY));
        route::poll(s, tx);
        assert!(old.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        let replacement = transport(s).take_request("spend.limits.status", json!({}));
        assert!(replacement.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn losing_an_allowance_while_status_is_pending_starts_no_allowance() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        let old = transport(s).take_request("spend.limits.status", json!({}));
        issue_list(s, tx, 1);
        let mut without = listed_key();
        without.as_object_mut().unwrap().remove("charge_allowance");
        list(s, vec![without]);
        route::poll(s, tx);
        assert_no_cost(s);
        assert!(old.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        assert_no_cost(s);
    });
}

#[test]
fn changing_the_expanded_key_rejects_the_old_status() {
    const OTHER: &str = "apikey:tavily:search";
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        list(s, vec![listed_key(), listed_key_as(OTHER, "3", "request")]);
        route::poll(s, tx);
        assert!(s.panes.sign_ins.vault.open_row(KEY));
        route::poll(s, tx);
        let old = transport(s).take_request("spend.limits.status", json!({}));
        assert!(s.panes.sign_ins.vault.open_row(OTHER));
        route::poll(s, tx);
        let current = transport(s).take_request("spend.limits.status", json!({}));
        assert!(old.answer(Ok(STATUS.to_vec())));
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        assert_eq!(balance(s), &BalanceState::Pending);
        assert!(current.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [OTHER]}));
    });
}

#[test]
fn a_matching_filter_and_a_catalog_name_change_do_not_churn_a_live_status() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        let status = transport(s).take_request("spend.limits.status", json!({}));
        s.panes.sign_ins.search = TextEdit::new("OpenAI");
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        answer_catalog_name(s, "Zinnia");
        route::poll(s, tx);
        assert!(transport(s).requests.is_empty());
        assert!(status.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn zinnia_catalog_names_hide_and_restore_demand_across_reconnect() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        s.panes.sign_ins.search = TextEdit::new("Zinnia");
        assert!(s.panes.sign_ins.vault.open_row(KEY));
        route::poll(s, tx);
        assert_no_cost(s);

        // The catalog name alone reveals the expanded row: no new list or input.
        answer_catalog_name(s, "Zinnia");
        route::poll(s, tx);
        transport(s).take_request("spend.limits.status", json!({}));

        transport(s).epoch = Some(2);
        route::poll(s, tx);
        assert!(transport(s).requests.is_empty());
        list(s, vec![listed_key()]);
        route::poll(s, tx);
        let current = transport(s).take_request("spend.limits.status", json!({}));

        // The retained name made the row visible until this generation's name
        // answer replaces it. Its status, later in the same drain, is retired.
        answer_catalog_name(s, "Andromeda");
        assert!(current.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        assert_no_cost(s);

        issue_list(s, tx, 1);
        let mut restored = listed_key();
        restored["name"] = json!("Zinnia");
        list(s, vec![restored]);
        route::poll(s, tx);
        let fresh = transport(s).take_request("spend.limits.status", json!({}));
        assert!(fresh.answer(Ok(STATUS.to_vec())));
        route::poll(s, tx);
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn a_failed_allowance_call_is_not_a_calendar_contradiction() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        answer_status(s, tx);
        let request = transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
        assert!(request.answer(Err(failed_call())));
        assert!(route::poll(s, tx));
        assert_eq!(balance(s), &BalanceState::Unavailable);
        tick(s, 29.999, 0);
        assert!(!route::poll(s, tx));
        assert!(transport(s).requests.is_empty());
        tick(s, 0.001, 0);
        assert!(!route::poll(s, tx));
        transport(s).take_request("allowance.left", json!({"credentials": [KEY]}));
    });
}

#[test]
fn the_two_recorded_listings_resolve_to_one_expanded_subject() {
    let (mut rt, _) = windows();
    rt.update(|s, tx| {
        open(s, tx);
        let row = s.panes.sign_ins.vault.rows().unwrap()[0].clone();
        let sections = alfonso_core::sign_ins::uses::sections(&row);
        assert_eq!(sections.len(), 2);
        for section in sections {
            let at = Listing::new(section, KEY);
            s.panes.sign_ins.opened_in = Some(at);
            assert!(!route::poll(s, tx));
            assert_eq!(transport(s).requests.len(), 1);
        }
        transport(s).take_request("spend.limits.status", json!({}));
    });
}
