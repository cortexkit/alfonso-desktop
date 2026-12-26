//! The Abilities tab in a window: Browser and Computer Use's pinned
//! list read as the page opens; ticking an ability reads what it may reach
//! and opens its list; a pick makes Save name this computer's check; and
//! Save sends one grant, with the choices' digest and the picks unchanged,
//! under the one operation its press authorized, never again on its own.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::panes::computer_check;
use alfonso_core::panes::persona_config::abilities as ability_rules;
use alfonso_core::panes::persona_config::plugins::SAVE_KIND;
use alfonso_core::wire::Op;
use rune::{Key, KeyEvent, Runtime};
use serde_json::{Value, json};

use super::*;
use crate::dialog::details::tests::{Calls, default_reply, element, sent, text};
use crate::screen_tests::settle;

mod address;
mod batch;
mod changes;
mod readers;
mod search;
mod together;
mod unavailable;
mod unconfirmed;
mod versions;

const CALENDAR: &str = "@cortexkit/ability-calendar";
const WORK_1: &str = "s77c223629b2459a5a2808aca";
const WORK_2: &str = "sb043ebca3238b859f51038f4";
const DIGEST: &str = "sha256:c908b2c2651bcb32947090fee432bee84a4eb56845818b7fe41d2c3e5a65b52c";

/// The details of the sample Alfonso, open, with Browser and Computer Use
/// answering its list with the pinned `list`, each choices read with
/// `choices` and each grant or revoke with `switch`, all by name of their
/// pinned replies.
fn window(
    list: &'static str,
    choices: &'static str,
    switch: &'static str,
) -> (Runtime<App>, String, Calls) {
    let (rt, id, calls, _) = window_listing(list, choices, switch);
    (rt, id, calls)
}

/// What the stand-in for Browser and Computer Use answers the list with,
/// which a test changes before the list is read again.
type Listing = Rc<RefCell<String>>;

/// As [`window`], with the list's answer held where the test can change
/// it.
fn window_listing(
    list: &'static str,
    choices: &'static str,
    switch: &'static str,
) -> (Runtime<App>, String, Calls, Listing) {
    let (rt, id, calls, listing, _) = stand_in(list, choices, switch);
    (rt, id, calls, listing)
}

/// As [`window_listing`], with the choices' answer held where the test can
/// change it too.
fn stand_in(
    list: &'static str,
    choices: &'static str,
    switch: &'static str,
) -> (Runtime<App>, String, Calls, Listing, Listing) {
    let (mut rt, id, calls) = crate::dialog::details::tests::window();
    let seen = calls.clone();
    let listing = Listing::new(RefCell::new(ability_scenes::reply(list).to_owned()));
    let choosing = Listing::new(RefCell::new(ability_scenes::reply(choices).to_owned()));
    let (lists, chooses) = (listing.clone(), choosing.clone());
    rt.update(move |s, _| {
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let reply = match op {
                Op::AbilityAccessList => lists.borrow().clone(),
                Op::AbilityAccessChoices => chooses.borrow().clone(),
                Op::AbilityAccessGrant | Op::AbilityAccessRevoke => {
                    ability_scenes::reply(switch).to_owned()
                }
                Op::PluginAccessList => {
                    seen.borrow_mut().push((op, params));
                    return Ok(scenes::plugins_reply("granted").to_string().into_bytes());
                }
                _ => return default_reply(&seen, op, params),
            };
            seen.borrow_mut().push((op, params));
            Ok(reply.trim_end().as_bytes().to_vec())
        }));
    });
    // The details read the abilities as they open, which is only once the
    // test has set what they are answered.
    (rt, id, calls, listing, choosing)
}

/// Draws frames until `done` holds, failing after a second's worth.
fn wait_for(rt: &mut Runtime<App>, what: &str, done: impl Fn(&Runtime<App>) -> bool) {
    for _ in 0..60 {
        if done(rt) {
            return;
        }
        settle(rt, 1);
    }
    panic!("waited in vain for {what}");
}

fn page_open(rt: &Runtime<App>) -> bool {
    super::page_open(rt)
}

/// Opens the details, shows their Abilities page and waits for its rows.
fn open_page(rt: &mut Runtime<App>) {
    open_page_showing(rt, "Reminders");
}

/// The same for a list with the ability titled `title`.
fn open_page_showing(rt: &mut Runtime<App>, title: &str) {
    super::open_details(rt);
    crate::dialog::details::tests::turn_to(
        rt,
        alfonso_core::panes::details_dialog::window::Part::Tools,
    );
    wait_for(rt, "the page's tabs", page_open);
    crate::dialog::details::tests::press(rt, &tab_key(Tab::Abilities));
    wait_for(rt, "the page's abilities", |rt| text(rt, title));
}

fn note(rt: &Runtime<App>) -> Option<String> {
    element(rt, |e| e.key.as_deref() == Some("persona-config-note")).and_then(|e| e.text)
}

/// Gives the keyboard to the control `key` and presses `with` on it.
fn key_on(rt: &mut Runtime<App>, key: String, with: Key) {
    rt.update(move |_, tx| crate::ui::focus(tx, key));
    settle(rt, 3);
    rt.key(KeyEvent::from(with));
    settle(rt, 3);
}

fn space(rt: &mut Runtime<App>, key: String) {
    key_on(rt, key, Key::Text(" ".into()));
}

/// Opens the row of an ability that is on by the line under its name, once
/// that says what to choose or what is chosen, as the person does.
fn open_row(rt: &mut Runtime<App>, ability: &str) {
    wait_for(rt, "the way to its choices", |rt| {
        let row = unavailable::row(rt, ability);
        row.asks.is_some() || row.chosen.is_some()
    });
    let page = opened(&rt.state, crate::state::FIRST).expect("the page is open");
    if !one_list::is_open(page, ability) {
        key_on(rt, ability_key(ability, "reads"), Key::Enter);
    }
}

fn pick_key(option: &str) -> String {
    ability_key(CALENDAR, &format!("pick-calendar-{option}"))
}

fn save_with_check() -> String {
    computer_check::verify_to("Save")
}

/// Ticking Calendar reads its choices and opens its list, with nothing
/// picked; Save waits, naming the list, until a calendar is picked. Then
/// one press on Save, under the check's words, authorizes exactly one grant
/// that sends the digest and the pick as the choices gave them, once.
#[test]
fn turning_calendar_on_picks_a_calendar_and_save_grants_it_once() {
    let (mut rt, id, calls) = window("list.none", "choices.ungranted", "grant");
    open_page(&mut rt);
    assert_eq!(
        sent(&calls, Op::AbilityAccessList),
        [json!({"agent_id": id})]
    );
    assert!(text(&rt, "0 of 3 on"));
    assert!(
        sent(&calls, Op::AbilityAccessChoices).is_empty(),
        "opening the page reads no off ability's choices"
    );
    let check = element(&rt, |e| {
        e.key.as_deref() == Some(ability_key(CALENDAR, "check").as_str())
    })
    .expect("Calendar's check");
    assert_eq!(check.role, "switch");
    assert_eq!(check.label.as_deref(), Some("Calendar"));

    space(&mut rt, ability_key(CALENDAR, "check"));
    open_row(&mut rt, CALENDAR);
    wait_for(&mut rt, "Calendar's list", |rt| {
        text(rt, "Calendars it may read") && text(rt, "Choose up to 2")
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        [json!({"ability": CALENDAR, "agent_id": id})]
    );
    assert_eq!(
        note(&rt).as_deref(),
        Some("Choose at least one calendar first.")
    );
    let _ = crate::gate::take_authorized();
    crate::dialog::details::tests::press(&mut rt, SAVE);
    settle(&mut rt, 3);
    assert!(
        sent(&calls, Op::AbilityAccessGrant).is_empty(),
        "Save waits"
    );
    assert!(crate::gate::take_authorized().is_empty());

    space(&mut rt, pick_key(WORK_1));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert!(text(&rt, &save_with_check()));
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", super::page_done);
    let grant = json!({
        "ability": CALENDAR,
        "agent_id": id,
        "picks": {"calendar": [WORK_1]},
        "reach_digest": DIGEST,
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessGrant),
        std::slice::from_ref(&grant)
    );
    assert!(sent(&calls, Op::AbilityAccessRevoke).is_empty());
    assert!(sent(&calls, Op::CoreAgentConfigure).is_empty());
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(
        (authorized[0].kind, authorized[0].target.as_str()),
        (SAVE_KIND, id.as_str())
    );
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        json!([{"method": "ability_access.grant", "params": grant}])
    );
}

/// A declined check leaves Calendar off and says so on its row, which
/// keeps the person's tick; the app asks no second time on its own, and
/// reads the list again.
#[test]
fn a_declined_check_stays_on_the_row_and_is_never_asked_again() {
    let (mut rt, _, calls) = window("list.none", "choices.ungranted", "declined");
    open_page(&mut rt);
    space(&mut rt, ability_key(CALENDAR, "check"));
    open_row(&mut rt, CALENDAR);
    wait_for(&mut rt, "Calendar's list", |rt| {
        text(rt, "Calendars it may read")
    });
    space(&mut rt, pick_key(WORK_1));
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the row's refusal", |rt| {
        text(
            rt,
            &format!("Calendar stays off. {}.", computer_check::DID_NOT_COMPLETE),
        )
    });
    settle(&mut rt, 30);
    assert!(page_open(&rt), "a refusal leaves the page open");
    assert_eq!(sent(&calls, Op::AbilityAccessGrant).len(), 1);
    assert!(text(&rt, &save_with_check()), "Save can try again");
    wait_for(&mut rt, "the list read again", |_| {
        sent(&calls, Op::AbilityAccessList).len() == 2
    });
}

/// An ability that is on has its choices read as the page opens, and says
/// what it reads; that line opens its list, pre-ticked, and a changed pick
/// is a grant under the check's words. Unticking it is a revoke, with no
/// check.
#[test]
fn an_on_abilitys_reads_line_opens_its_list_and_unticking_revokes_it() {
    let (mut rt, id, calls) = window("list.granted", "choices.granted", "revoke");
    open_page(&mut rt);
    wait_for(&mut rt, "what Calendar reads", |rt| {
        text(rt, "Work \u{b7} 1")
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices),
        [json!({"ability": CALENDAR, "agent_id": id})],
        "only the ability that is on"
    );
    assert!(text(&rt, "1 of 3 on"));
    let reads = element(&rt, |e| {
        e.key.as_deref() == Some(ability_key(CALENDAR, "reads").as_str())
    })
    .expect("the reads line");
    assert_eq!(reads.role, "button");
    assert_eq!(
        reads.label.as_deref(),
        Some(ability_rules::change_label("Calendar").as_str())
    );
    key_on(&mut rt, ability_key(CALENDAR, "reads"), Key::Enter);
    wait_for(&mut rt, "Calendar's list", |rt| {
        text(rt, "Calendars it may read")
    });
    space(&mut rt, pick_key(WORK_2));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert!(text(&rt, &save_with_check()));
    // Pressing it again folds the row and keeps what was picked in it.
    key_on(&mut rt, ability_key(CALENDAR, "reads"), Key::Enter);
    assert!(!text(&rt, "Calendars it may read"), "folded");
    assert_eq!(note(&rt).as_deref(), Some("1 change"));

    space(&mut rt, ability_key(CALENDAR, "check"));
    assert_eq!(note(&rt).as_deref(), Some("1 change"));
    assert!(!text(&rt, &save_with_check()), "a revoke needs no check");
    crate::dialog::details::tests::press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", super::page_done);
    assert_eq!(
        sent(&calls, Op::AbilityAccessRevoke),
        [json!({"ability": CALENDAR, "agent_id": id})]
    );
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
}
