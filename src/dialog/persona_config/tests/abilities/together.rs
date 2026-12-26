//! The services and the computer's own abilities as one list: what stands
//! still while somebody switches, what a row that is switched off keeps in
//! sight, the search, and where Save leads while something is missing.

use alfonso_core::panes::details_dialog::window::Part;

use super::unavailable::{granted, refresh, relist, row, shows};
use super::*;
use crate::dialog::details::tests::{press, turn_to};
use crate::screen_tests::rect_of;

const CONTACTS: &str = "@cortexkit/ability-contacts";
const REMINDERS: &str = "@cortexkit/ability-reminders";
const DRIVE: &str = "@cortexkit/plugin-drive";
const NOTION: &str = "@cortexkit/plugin-notion";

/// Where every row of the list stands, top and height.
fn places(rt: &Runtime<App>) -> Vec<(String, [f32; 2])> {
    let services = [NOTION, DRIVE].map(|package| plugin_key(package, "row"));
    let own = [REMINDERS, CALENDAR, CONTACTS].map(|ability| ability_key(ability, "row"));
    services
        .into_iter()
        .chain(own)
        .map(|key| {
            let [_, y, _, h] = rect_of(rt, &key).unwrap_or_else(|| panic!("{key} is drawn"));
            (key, [y, h])
        })
        .collect()
}

fn escape(rt: &mut Runtime<App>) {
    rt.key(KeyEvent::from(Key::Escape));
    settle(rt, 3);
}

/// Those that are on stand first when the page opens. Then nothing moves:
/// not as somebody switches, not as the choices of what they switched on
/// arrive, and not when the lists are read again. The next opening of the
/// page puts them in order afresh.
#[test]
fn rows_stand_still_while_somebody_switches() {
    let (mut rt, id, calls, listing) = window_listing("list.none", "choices.ungranted", "grant");
    relist(&listing, &[REMINDERS], granted);
    open_page(&mut rt);
    settle(&mut rt, 10);
    let before = places(&rt);
    assert!(
        before.windows(2).all(|pair| pair[0].1[0] < pair[1].1[0]),
        "those that are on come first under each heading: {before:?}"
    );
    space(&mut rt, ability_key(CALENDAR, "check"));
    assert_eq!(places(&rt), before, "at the switch itself");
    wait_for(&mut rt, "what is still to be chosen", |rt| {
        row(rt, CALENDAR).asks.is_some()
    });
    settle(&mut rt, 10);
    assert_eq!(places(&rt), before, "as its choices arrived");
    space(&mut rt, ability_key(REMINDERS, "check"));
    space(&mut rt, plugin_key(DRIVE, "check"));
    settle(&mut rt, 10);
    assert_eq!(places(&rt), before, "as others were switched");

    relist(&listing, &[CONTACTS], granted);
    refresh(&mut rt, &calls, &id);
    settle(&mut rt, 10);
    assert_eq!(places(&rt), before, "as the list was read again");
    turn_to(&mut rt, Part::Memory);
    turn_to(&mut rt, Part::Abilities);
    settle(&mut rt, 10);
    let top = |ability| rect_of(&rt, &ability_key(ability, "row")).unwrap()[1];
    assert!(top(CONTACTS) < top(CALENDAR), "the page opened again");
}

/// An open row that is switched off keeps its lists where they are, out of
/// reach, so that nothing under it jumps.
#[test]
fn a_row_switched_off_stays_open_and_quiet() {
    let (mut rt, _, _) = window("list.granted", "choices.granted", "revoke");
    open_page(&mut rt);
    open_row(&mut rt, CALENDAR);
    wait_for(&mut rt, "Calendar's list", |rt| {
        shows(rt, &ability_key(CALENDAR, "lists"))
    });
    settle(&mut rt, 5);
    let below = rect_of(&rt, &ability_key(CONTACTS, "row"));
    space(&mut rt, ability_key(CALENDAR, "check"));
    settle(&mut rt, 10);
    assert_eq!(rect_of(&rt, &ability_key(CONTACTS, "row")), below);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.inert && e.key.as_deref() == Some(ability_key(CALENDAR, "lists").as_str())),
        "what it read stays in sight, out of reach"
    );
}

/// Escape closes an open row before it means the window.
#[test]
fn escape_folds_an_open_row_first() {
    let (mut rt, _, _) = window("list.granted", "choices.granted", "revoke");
    open_page(&mut rt);
    key_on(&mut rt, plugin_key(NOTION, "more"), Key::Enter);
    assert!(shows(&rt, &plugin_key(NOTION, "opened")));
    escape(&mut rt);
    assert!(!shows(&rt, &plugin_key(NOTION, "opened")));
    assert!(page_open(&rt), "the window stays");
    escape(&mut rt);
    assert!(rt.state.windows.first().dialog.is_none());
}

/// Twelve rows are looked through; the thirteenth brings one search over both
/// headings. Escape in it empties it and leaves the window.
#[test]
fn a_long_list_gets_one_search_over_both_headings() {
    let rows = |count: usize| {
        let mut list: Value = serde_json::from_str(ability_scenes::reply("list.none")).unwrap();
        let all = list["result"]["abilities"].as_array_mut().unwrap();
        for at in all.len()..count {
            let mut one = all[0].clone();
            one["ability"] = json!(format!("@example/ability-room-{at}"));
            one["title"] = json!(format!("Room {at}"));
            all.push(one);
        }
        list.to_string()
    };
    // Beside the two services.
    let (mut rt, id, calls, listing) = window_listing("list.none", "choices.ungranted", "grant");
    *listing.borrow_mut() = rows(10);
    open_page(&mut rt);
    settle(&mut rt, 5);
    assert!(!shows(&rt, one_list::SEARCH), "twelve rows need none");
    *listing.borrow_mut() = rows(11);
    refresh(&mut rt, &calls, &id);
    wait_for(&mut rt, "the search", |rt| shows(rt, one_list::SEARCH));

    key_on(
        &mut rt,
        one_list::SEARCH.into(),
        Key::Text("reminders".into()),
    );
    assert!(shows(&rt, &ability_key(REMINDERS, "row")));
    assert!(!shows(&rt, &ability_key(CALENDAR, "row")));
    assert!(!shows(&rt, &plugin_key(NOTION, "row")));
    escape(&mut rt);
    assert!(shows(&rt, &ability_key(CALENDAR, "row")) && shows(&rt, &plugin_key(NOTION, "row")));
    key_on(&mut rt, one_list::SEARCH.into(), Key::Text("notion".into()));
    assert!(shows(&rt, &plugin_key(NOTION, "row")));
    assert!(!shows(&rt, &ability_key(REMINDERS, "row")));
}

/// While something of an ability is still to be chosen, Save sends nothing
/// and leads to it from any page, open and ready to choose.
#[test]
fn save_leads_to_what_is_still_to_be_chosen() {
    let (mut rt, _, calls) = window("list.none", "choices.ungranted", "grant");
    open_page(&mut rt);
    space(&mut rt, ability_key(CALENDAR, "check"));
    wait_for(&mut rt, "what is still to be chosen", |rt| {
        row(rt, CALENDAR).asks.is_some()
    });
    turn_to(&mut rt, Part::Memory);
    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "Calendar's list", |rt| {
        shows(rt, &pick_key(WORK_1))
    });
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    assert!(crate::gate::take_authorized().is_empty());
}
