//! Letting an Alfonso make changes, in a window: the tick under an ability
//! that is on, what one press on Save sends for it and whether it names this
//! computer's check, with the replies recorded in
//! `fixtures/ability-changes-v1-1223d-pretag`.

use super::batch::window_with_choices;
use super::*;
use crate::dialog::details::tests::press;
use crate::dialog::persona_config::change_scenes::{list_reply, save_reply};

/// A window over the recorded list `list`, in which every grant is answered
/// with `changes` as what holds now, in the shape of the recorded batch.
fn window(list: &str, changes: bool) -> (Runtime<App>, String, Calls) {
    let mut answer = save_reply("a mixed batch");
    let items = answer["result"]["items"].as_array_mut().unwrap();
    items.truncate(1);
    items[0]["changes"] = json!(changes);
    let (rt, id, calls, _) =
        window_with_choices(list_reply(list).to_string(), answer.to_string(), |_| {
            ability_scenes::reply("choices.granted").to_owned()
        });
    (rt, id, calls)
}

fn tick(rt: &Runtime<App>) -> rune::ElementInfo {
    let key = ability_key(CALENDAR, "changes");
    element(rt, |e| e.key.as_deref() == Some(key.as_str())).expect("the tick for changes")
}

/// The one grant sent, for Calendar as it reads now.
fn grant(id: &str, changes: bool) -> Value {
    json!({"agent_id": id, "items": [{
        "ability": CALENDAR,
        "changes": changes,
        "picks": {"calendar": [WORK_1]},
        "reach_digest": DIGEST,
    }]})
}

fn toggled(rt: &mut Runtime<App>) {
    open_page(rt);
    wait_for(rt, "what Calendar reads", |rt| text(rt, "Work \u{b7} 1"));
    open_row(rt, CALENDAR);
    space(rt, ability_key(CALENDAR, "changes"));
    wait_for(rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
}

#[test]
fn letting_calendar_make_changes_names_the_check_and_sends_one_grant() {
    let (mut rt, id, calls) = window("reading only", true);
    toggled(&mut rt);
    let shown = tick(&rt);
    assert_eq!(shown.role, "checkbox");
    assert_eq!(
        shown.label.as_deref(),
        Some("Calendar: it can make changes")
    );
    assert!(text(&rt, ability_rules::CHANGES));
    assert!(text(&rt, &save_with_check()));
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", |rt| {
        super::super::page_done(rt)
    });
    assert_eq!(sent(&calls, Op::AbilityAccessGrant), [grant(&id, true)]);
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

#[test]
fn taking_changes_away_says_save_alone() {
    let (mut rt, id, calls) = window("changes on", false);
    toggled(&mut rt);
    assert!(!text(&rt, &save_with_check()) && text(&rt, "Save"));
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", |rt| {
        super::super::page_done(rt)
    });
    assert_eq!(sent(&calls, Op::AbilityAccessGrant), [grant(&id, false)]);
}

/// Only the access could be saved: the page stays open to say so, and sends
/// nothing again by itself.
#[test]
fn an_access_saved_without_its_changes_keeps_the_page_open() {
    let (mut rt, _, calls) = window("reading only", false);
    toggled(&mut rt);
    press(&mut rt, SAVE);
    wait_for(&mut rt, "why only reading is on", |rt| {
        text(
            rt,
            "Calendar is on, but only for reading. Turn changes on again to try once more.",
        )
    });
    settle(&mut rt, 30);
    assert!(page_open(&rt) && note(&rt).is_none());
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
}

/// A computer that can't keep the permission shows no tick.
#[test]
fn a_list_without_changes_shows_no_tick() {
    let (mut rt, _, _) = window("unsupported", false);
    open_page(&mut rt);
    space(&mut rt, ability_key(CALENDAR, "check"));
    open_row(&mut rt, CALENDAR);
    wait_for(&mut rt, "Calendar's list", |rt| {
        text(rt, "Calendars it may read")
    });
    assert!(!text(&rt, ability_rules::CHANGES));
}
