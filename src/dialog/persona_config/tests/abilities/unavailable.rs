//! The Abilities tab in a window when Browser and Computer Use lists an
//! installed ability that can't run on this computer: its row says why and
//! what to do, keeps a saved grant checked, and lets the person turn that
//! grant off, or undo that, and nothing else. No choices are read for it,
//! on opening, after a refresh or on opening the page again. A turn-on or
//! picks staged before it stopped running are dropped and don't come back
//! when it runs again, and a press that was already on its way changes
//! nothing; Save sends a pending turn-off alone, once.

use alfonso_core::panes::persona_config::Check;
use alfonso_core::panes::persona_config::abilities::{AbilityRow, Body};
use alfonso_core::wire::ability_access::{self, Ability};
use rune::Mods;

use super::*;
use crate::dialog::details::tests::press;
use crate::shown::Shown;

const CONTACTS: &str = "@cortexkit/ability-contacts";
const REMINDERS: &str = "@cortexkit/ability-reminders";
const UNLISTED: &str = "@acme/ability-sample-unlisted";
const REVOKED: &str = ability_scenes::REVOKED;

/// The Abilities row for `id` as the page in the first window shows it.
pub(super) fn row(rt: &Runtime<App>, id: &str) -> AbilityRow {
    let page = opened(&rt.state, crate::state::FIRST).expect("the page is open");
    let place = ability_place(&rt.state, page);
    let (read, _) = ability_read(&rt.state, page, place.as_ref());
    match ability_rules::section(&read, &page.abilities).body {
        Body::Rows(rows) => rows
            .into_iter()
            .find(|row| row.ability == id)
            .unwrap_or_else(|| panic!("no row {id}")),
        other => panic!("no rows: {other:?}"),
    }
}

/// Whether the control or line `key` is drawn.
pub(super) fn shows(rt: &Runtime<App>, key: &str) -> bool {
    element(rt, |e| e.key.as_deref() == Some(key)).is_some()
}

/// Whether `option` is picked in the lists `ability` shows now.
pub(super) fn picked(rt: &Runtime<App>, ability: &str, option: &str) -> bool {
    row(rt, ability)
        .lists
        .iter()
        .flatten()
        .flat_map(|list| &list.options)
        .any(|held| held.id == option && held.picked)
}

pub(super) fn pick_of(ability: &str, option: &str) -> String {
    ability_key(ability, &format!("pick-calendar-{option}"))
}

/// Changes, by `edit`, each of `ids` in what the list answers next, and
/// gives that list.
pub(super) fn relist(listing: &Listing, ids: &[&str], edit: impl Fn(&mut Value)) -> Vec<Ability> {
    let mut list: Value = serde_json::from_str(&listing.borrow()).expect("the list is JSON");
    for row in list["result"]["abilities"]
        .as_array_mut()
        .expect("the list's rows")
    {
        if row["ability"].as_str().is_some_and(|id| ids.contains(&id)) {
            edit(row);
        }
    }
    *listing.borrow_mut() = list.to_string();
    ability_access::listed(listing.borrow().as_bytes()).expect("the changed list decodes")
}

fn cant_run(row: &mut Value) {
    row["unavailable"] = json!("ability_changed");
}

fn runs(row: &mut Value) {
    row.as_object_mut()
        .expect("a row is an object")
        .remove("unavailable");
}

pub(super) fn granted(row: &mut Value) {
    row["state"] = json!("granted");
}

/// Leaves each of `ids` out of what the list answers next.
fn unlist(listing: &Listing, ids: &[&str]) {
    let mut list: Value = serde_json::from_str(&listing.borrow()).expect("the list is JSON");
    list["result"]["abilities"]
        .as_array_mut()
        .expect("the list's rows")
        .retain(|row| !row["ability"].as_str().is_some_and(|id| ids.contains(&id)));
    *listing.borrow_mut() = list.to_string();
}

/// How many reads of choices were sent for each of `abilities`.
pub(super) fn reads_of<const N: usize>(calls: &Calls, abilities: [&str; N]) -> [usize; N] {
    let sent = sent(calls, Op::AbilityAccessChoices);
    abilities.map(|ability| {
        sent.iter()
            .filter(|params| params["ability"] == ability)
            .count()
    })
}

/// Reads the list again, as after a Save, and waits for its answer.
pub(super) fn refresh(rt: &mut Runtime<App>, calls: &Calls, id: &str) {
    let reads = sent(calls, Op::AbilityAccessList).len();
    let agent = id.to_owned();
    rt.update(move |s, _| {
        crate::source::agent_dialogs::persona_config::read_abilities_again(&mut s.data, &agent);
    });
    wait_for(rt, "the list read again", |_| {
        sent(calls, Op::AbilityAccessList).len() > reads
    });
    settle(rt, 3);
}

/// The withdrawn version's saved grant stays checked, with why it can't
/// run and what to do, and no choices are read for it. The rows with no
/// grant take neither a press nor the keyboard. Space turns the grant off
/// and on again, which leaves nothing for Save; turned off again, one
/// press on Save authorizes and sends exactly one revoke, and no grant.
#[test]
fn a_kept_grant_that_cant_run_stays_checked_and_save_sends_one_revoke() {
    let (mut rt, id, calls) = window("list.unavailable", "choices.granted", "revoke");
    open_page(&mut rt);
    assert!(text(&rt, "1 of 7 on"));
    // What the person can do stands in the opened row, under why it can't run.
    for ability in [REVOKED, UNLISTED] {
        key_on(&mut rt, ability_key(ability, "more"), Key::Enter);
    }
    for words in [
        "The publisher withdrew this version.",
        "Remove it, or install a fixed version from the Catalog page.",
        "This ability is being replaced or removed on this computer. Try again in a moment.",
        "Use this ability on a computer that it supports.",
    ] {
        assert!(text(&rt, words), "{words}");
    }
    settle(&mut rt, 10);
    assert!(
        sent(&calls, Op::AbilityAccessChoices).is_empty(),
        "no choices are read for an ability that can't run, granted or not"
    );
    let revoked = row(&rt, REVOKED);
    assert_eq!((revoked.check, revoked.checkable), (Check::On, true));
    assert!(!shows(&rt, &ability_key(REVOKED, "reads")));
    let check = element(&rt, |e| {
        e.key.as_deref() == Some(ability_key(REVOKED, "check").as_str())
    })
    .expect("the withdrawn version's check");
    assert!(check.focusable && !check.disabled);

    let unlisted = element(&rt, |e| {
        e.key.as_deref() == Some(ability_key(UNLISTED, "check").as_str())
    })
    .expect("the unlisted platform's check");
    assert!(unlisted.disabled && !unlisted.focusable);
    press(&mut rt, &ability_key(UNLISTED, "check"));
    settle(&mut rt, 3);
    assert_eq!(row(&rt, UNLISTED).check, Check::Off);
    assert_eq!(note(&rt), None);
    assert!(sent(&calls, Op::AbilityAccessChoices).is_empty());

    space(&mut rt, ability_key(REVOKED, "check"));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert_eq!(row(&rt, REVOKED).check, Check::Off);
    assert!(!text(&rt, &save_with_check()), "a revoke needs no check");
    space(&mut rt, ability_key(REVOKED, "check"));
    wait_for(&mut rt, "no change", |rt| note(rt).is_none());
    assert_eq!(row(&rt, REVOKED).check, Check::On);
    let _ = crate::gate::take_authorized();
    // Save by its chord: with nothing to save it does nothing. Unlike a
    // click, a key can't join the click on Save below into a double click,
    // which the input gate would refuse.
    rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods {
            cmd: true,
            ..Mods::default()
        },
    });
    settle(&mut rt, 3);
    assert!(crate::gate::take_authorized().is_empty(), "nothing to save");

    space(&mut rt, ability_key(REVOKED, "check"));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", |rt| {
        super::super::page_done(rt)
    });
    let revoke = json!({"ability": REVOKED, "agent_id": id});
    assert_eq!(
        sent(&calls, Op::AbilityAccessRevoke),
        std::slice::from_ref(&revoke)
    );
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    assert!(sent(&calls, Op::AbilityAccessChoices).is_empty());
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        json!([{"method": "ability_access.revoke", "params": revoke}])
    );
}

/// Contacts ticked on and picked and Calendar's picks changed, by pointer,
/// and Reminders' grant turned off by key. A refresh says all three can't
/// run: Calendar stays checked with its list folded, Contacts shows off,
/// only Reminders' turn-off is left, and no choices are read. When they
/// run again, neither the turn-on nor the picks come back; the choices of
/// the two saved grants are read once afresh, and Contacts' not at all.
/// Save sends Reminders' revoke alone.
#[test]
fn staged_grants_are_dropped_when_abilities_stop_running_and_dont_return() {
    let (mut rt, id, calls, listing) = window_listing("list.granted", "choices.granted", "revoke");
    relist(&listing, &[REMINDERS], granted);
    open_page(&mut rt);
    wait_for(&mut rt, "what Calendar reads", |rt| {
        text(rt, "Work \u{b7} 1")
    });
    // Contacts first: once Calendar's list opens it pushes Contacts' row
    // further down the panel, possibly out of sight, where a click would
    // miss it.
    press(&mut rt, &ability_key(CONTACTS, "check"));
    open_row(&mut rt, CONTACTS);
    wait_for(&mut rt, "Contacts' list", |rt| {
        shows(rt, &ability_key(CONTACTS, "lists"))
    });
    press(&mut rt, &pick_of(CONTACTS, WORK_2));
    press(&mut rt, &ability_key(CALENDAR, "reads"));
    wait_for(&mut rt, "Calendar's list", |rt| {
        shows(rt, &ability_key(CALENDAR, "lists"))
    });
    press(&mut rt, &pick_of(CALENDAR, WORK_2));
    space(&mut rt, ability_key(REMINDERS, "check"));
    wait_for(&mut rt, "three changes", |rt| {
        note(rt).as_deref() == Some("3 changes")
    });
    let all = [CALENDAR, CONTACTS, REMINDERS];
    assert_eq!(reads_of(&calls, all), [1, 1, 1], "before");

    relist(&listing, &all, cant_run);
    refresh(&mut rt, &calls, &id);
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    for ability in all {
        assert!(row(&rt, ability).unusable.is_some(), "{ability}");
        assert!(!shows(&rt, &ability_key(ability, "lists")), "{ability}");
    }
    assert!(!shows(&rt, &ability_key(CALENDAR, "reads")));
    assert_eq!(row(&rt, CALENDAR).check, Check::On);
    assert_eq!(row(&rt, CONTACTS).check, Check::Off);
    assert!(!row(&rt, CONTACTS).checkable);
    assert_eq!(row(&rt, REMINDERS).check, Check::Off);
    assert!(!text(&rt, &save_with_check()));
    assert_eq!(reads_of(&calls, all), [1, 1, 1], "while they can't run");

    relist(&listing, &all, runs);
    refresh(&mut rt, &calls, &id);
    wait_for(&mut rt, "what Calendar reads, read afresh", |rt| {
        text(rt, "Work \u{b7} 1")
    });
    settle(&mut rt, 10);
    assert_eq!(reads_of(&calls, all), [2, 1, 2], "once they run again");
    assert_eq!(note(&rt).as_deref(), Some("1 change"));
    assert!(!picked(&rt, CALENDAR, WORK_2), "the staged pick is gone");
    assert_eq!(row(&rt, CONTACTS).check, Check::Off);
    assert_eq!(row(&rt, REMINDERS).check, Check::Off);

    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "the details again", |rt| {
        super::super::page_done(rt)
    });
    assert_eq!(
        sent(&calls, Op::AbilityAccessRevoke),
        [json!({"ability": REMINDERS, "agent_id": id})]
    );
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// Presses made on rows drawn before a read said the abilities can't run
/// arrive after it, before the page has looked at it: a pick, an opener,
/// a tick and Save. None changes a row or reads choices, and Save sends
/// Reminders' pending turn-off alone, never the staged grants. Opening
/// the page again reads no choices for them either.
#[test]
fn presses_on_their_way_and_opening_again_change_nothing_that_cant_run() {
    let (mut rt, id, calls, listing) = window_listing("list.granted", "choices.granted", "revoke");
    relist(&listing, &[REMINDERS], granted);
    open_page(&mut rt);
    wait_for(&mut rt, "what Calendar reads", |rt| {
        text(rt, "Work \u{b7} 1")
    });
    // Reminders first, by pointer, while no list above it has opened, so
    // its row is still in sight for the click.
    press(&mut rt, &ability_key(REMINDERS, "check"));
    key_on(&mut rt, ability_key(CALENDAR, "reads"), Key::Enter);
    wait_for(&mut rt, "Calendar's list", |rt| {
        shows(rt, &ability_key(CALENDAR, "lists"))
    });
    space(&mut rt, pick_of(CALENDAR, WORK_2));
    space(&mut rt, ability_key(CONTACTS, "check"));
    open_row(&mut rt, CONTACTS);
    wait_for(&mut rt, "Contacts' list", |rt| {
        shows(rt, &ability_key(CONTACTS, "lists"))
    });
    space(&mut rt, pick_of(CONTACTS, WORK_2));
    wait_for(&mut rt, "three changes", |rt| {
        note(rt).as_deref() == Some("3 changes")
    });
    let choices = sent(&calls, Op::AbilityAccessChoices).len();

    let list = relist(&listing, &[CALENDAR, CONTACTS, REMINDERS], cant_run);
    let _ = crate::gate::take_authorized();
    let agent = id.clone();
    rt.update(move |s, tx| {
        Shown::apply(&mut s.data.configurations, |held| {
            held.reads
                .get_mut(&agent)
                .expect("the Fonso is followed")
                .abilities = Some(list);
            true
        });
        pick_ability(s, CALENDAR, ("calendar", WORK_1), &AccessAt::Here, tx);
        toggle_ability(s, CONTACTS, &AccessAt::Here, tx);
        save(s, tx);
    });
    wait_for(&mut rt, "the details again", |rt| {
        super::super::page_done(rt)
    });
    let revoke = json!({"ability": REMINDERS, "agent_id": id});
    assert_eq!(
        sent(&calls, Op::AbilityAccessRevoke),
        std::slice::from_ref(&revoke)
    );
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
    let authorized = crate::gate::take_authorized();
    assert_eq!(authorized.len(), 1);
    assert_eq!(
        serde_json::from_str::<Value>(&authorized[0].choice).unwrap(),
        json!([{"method": "ability_access.revoke", "params": revoke}])
    );
    assert_eq!(sent(&calls, Op::AbilityAccessChoices).len(), choices);

    open_page(&mut rt);
    wait_for(&mut rt, "why Calendar can't run", |rt| {
        shows(rt, &ability_key(CALENDAR, "unavailable"))
    });
    settle(&mut rt, 10);
    assert_eq!(
        sent(&calls, Op::AbilityAccessChoices).len(),
        choices,
        "opening the page again reads no choices for what can't run"
    );
    assert_eq!(row(&rt, CALENDAR).check, Check::On);
    assert!(!shows(&rt, &ability_key(CALENDAR, "reads")));
    assert_eq!(note(&rt), None);
}

/// Calendar's saved grant read its choices and Contacts was ticked on and
/// picked; then a successful list no longer names either. Nothing is read
/// for them while they are gone, and nothing staged is left. When both
/// come back they are new rows that start from the list: Contacts off with
/// no list, and only Calendar's saved grant reads its choices, once.
#[test]
fn a_row_that_goes_and_comes_back_starts_afresh_and_only_a_grant_reads_again() {
    let (mut rt, id, calls, listing) = window_listing("list.granted", "choices.granted", "revoke");
    open_page(&mut rt);
    wait_for(&mut rt, "what Calendar reads", |rt| {
        text(rt, "Work \u{b7} 1")
    });
    space(&mut rt, ability_key(CONTACTS, "check"));
    open_row(&mut rt, CONTACTS);
    wait_for(&mut rt, "Contacts' list", |rt| {
        shows(rt, &ability_key(CONTACTS, "lists"))
    });
    space(&mut rt, pick_of(CONTACTS, WORK_2));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    let both = [CALENDAR, CONTACTS];
    assert_eq!(reads_of(&calls, both), [1, 1], "before");
    let full = listing.borrow().clone();

    unlist(&listing, &both);
    refresh(&mut rt, &calls, &id);
    wait_for(&mut rt, "both rows gone", |rt| {
        !shows(rt, &ability_key(CALENDAR, "check")) && !shows(rt, &ability_key(CONTACTS, "check"))
    });
    assert_eq!(note(&rt), None, "nothing staged is left");
    assert_eq!(reads_of(&calls, both), [1, 1], "while they are gone");

    *listing.borrow_mut() = full;
    refresh(&mut rt, &calls, &id);
    wait_for(&mut rt, "what Calendar reads, read afresh", |rt| {
        text(rt, "Work \u{b7} 1")
    });
    settle(&mut rt, 10);
    assert_eq!(reads_of(&calls, both), [2, 1], "once they are back");
    assert_eq!(row(&rt, CONTACTS).check, Check::Off);
    assert!(!shows(&rt, &ability_key(CONTACTS, "lists")));
    assert_eq!(note(&rt), None);
}
