use alfonso_core::fleet_secret_card::samples::{DAY, day_record, recording};
use alfonso_core::panes::approvals_panel as panel;

use super::*;

fn sample(index: usize) -> Value {
    recording(DAY, "cases.json")["cases"][index].clone()
}

const MEMBER: &str = "0000000000000000000000000000000a";

#[test]
fn a_day_card_uses_the_same_hours_in_its_sheet_and_panel_row() {
    let _on = fleet_secret_card::allow_for_tests();
    let sample = sample(0);
    let card = card_of(&day_record(&sample));
    let at = sample["permission_expires_at_ms"].as_i64().unwrap();
    let mut w = Fleet::open(&card, Some(fleet_home(MEMBER)), trusted);
    w.update(move |s| {
        s.test_clock.as_ref().unwrap().set(at);
        s.model.now = at;
    });
    w.reopen();
    assert!(w.allow_drawn());
    assert!(w.reads("18h left"));
    let s = &w.rt.state;
    let approval = crate::approvals_panel::ordered(s)
        .into_iter()
        .find(|approval| approval.target() == panel::Target::Ask(card.id.clone()))
        .expect("the day card is still listed");
    let row = panel::row(
        &s.model,
        &s.data.approvals,
        approval,
        s.zone(),
        None,
        &|_| 1,
        &|_| false,
    );
    assert_eq!(row.time.unwrap().words, "18h left");
}

#[test]
fn the_day_card_does_not_send_a_choice_when_confirmation_crosses_its_end() {
    let _on = fleet_secret_card::allow_for_tests();
    let sample = sample(2);
    let card = card_of(&day_record(&sample));
    let at = sample["answer"]["at_ms"].as_i64().unwrap();
    let end = card.expires_at.unwrap();
    assert_eq!(at + 1, end);
    let mut w = Fleet::open(&card, Some(fleet_home(MEMBER)), trusted);
    w.update(move |s| {
        s.test_clock.as_ref().unwrap().set(at);
        s.model.now = at;
    });
    w.reopen();
    assert!(w.allow_drawn());
    w.press("1");
    assert_eq!(w.commits(), 1);
    let clock = w.rt.state.test_clock.as_ref().unwrap().clone();
    clock.set(end);
    let request = sample["statement"]["request_id"].as_str().unwrap();
    w.answer(Ok(commit_tests::granted(request)));
    assert!(w.choices().is_empty());
    assert_eq!(w.commits(), 1);
    w.update(move |s| s.model.now = end);
    assert!(!w.allow_drawn());
    assert!(w.reads("Expired"));
}
