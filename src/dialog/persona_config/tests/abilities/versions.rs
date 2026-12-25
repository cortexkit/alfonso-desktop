//! The Abilities tab in a window when Browser and Computer Use replaces an
//! installed ability by another version, with no list between that says
//! it is being replaced, or answers a read of its choices for a version
//! its list doesn't give. Choices of one version are never shown for
//! another; what the person staged for the replaced row is dropped, on a
//! page shown or covered, while the other rows keep theirs; a saved grant
//! reads its choices once afresh; and a mismatch the list doesn't settle
//! says the ability changed, reading nothing more until the page is
//! opened again.

use alfonso_core::panes::persona_config::Check;

use super::unavailable::{granted, pick_of, reads_of, refresh, relist, row, shows};
use super::*;
use crate::dialog::details::tests::press;

const CONTACTS: &str = "@cortexkit/ability-contacts";
const REMINDERS: &str = "@cortexkit/ability-reminders";

/// What Calendar's row says when its choices answered for another version
/// than its list's, even after the list was read again.
const CHANGED: &str =
    "Calendar changed on this computer. Reopen this page to check what it can access.";

/// Sets the version the choices' answer names.
fn choices_at(choosing: &Listing, version: &str) {
    let mut choices: Value = serde_json::from_str(&choosing.borrow()).expect("choices are JSON");
    choices["result"]["version"] = json!(version);
    *choosing.borrow_mut() = choices.to_string();
}

fn at(version: &'static str) -> impl Fn(&mut Value) {
    move |row| row["version"] = json!(version)
}

fn lists_read(calls: &Calls) -> usize {
    sent(calls, Op::AbilityAccessList).len()
}

/// Closes the page with Cancel, back to the Alfonso's details.
fn close_page(rt: &mut Runtime<App>) {
    press(rt, CANCEL);
    wait_for(rt, "the details again", |rt| {
        matches!(&*rt.state.windows.first().dialog, Some(Dialog::Details(_)))
    });
}

/// The page under the dialog that covers it, in the first window.
fn covered(rt: &Runtime<App>) -> &Opened {
    rt.state
        .windows
        .first()
        .covered_dialogs
        .iter()
        .find_map(|(dialog, _)| match dialog {
            Dialog::PersonaConfig(page) => Some(&**page),
            _ => None,
        })
        .expect("the page is covered")
}

/// Calendar's picks changed and Contacts ticked on and picked, by pointer,
/// and Reminders' saved grant turned off by key; then another page covers
/// this one. A read of the list gives Calendar and Reminders at a new
/// version, with no list between saying they were being replaced, and
/// Reminders no longer granted. Under the cover, Calendar's picks and
/// Reminders' turn-off are dropped and Contacts keeps its turn-on. Shown
/// again, Calendar's saved grant reads its choices once afresh, Reminders
/// reads none, and Save sends Contacts' grant alone.
#[test]
fn a_direct_replacement_drops_its_staged_edits_on_a_covered_page_and_reads_the_grant_once() {
    let (mut rt, id, calls, listing, choosing) =
        stand_in("list.granted", "choices.granted", "grant");
    relist(&listing, &[REMINDERS], granted);
    open_page(&mut rt);
    wait_for(&mut rt, "what Calendar reads", |rt| {
        text(rt, "Reads: Work \u{b7} 1")
    });
    // Contacts first: once Calendar's list opens it pushes Contacts' row
    // further down the panel, possibly out of sight, where a click would
    // miss it.
    press(&mut rt, &ability_key(CONTACTS, "check"));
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

    let agent = id.clone();
    rt.update(move |s, tx| {
        let read = s
            .data
            .configurations
            .of(&agent)
            .and_then(|held| held.read.clone())
            .expect("the configuration is read");
        s.cover_with_reader(
            tx.window_key(),
            Dialog::PersonaConfig(Box::new(Opened::preview("Cover", None, read))),
            None,
        );
    });
    settle(&mut rt, 3);
    relist(&listing, &[CALENDAR, REMINDERS], at("2.5.0"));
    relist(&listing, &[REMINDERS], |row| row["state"] = json!("none"));
    choices_at(&choosing, "2.5.0");
    refresh(&mut rt, &calls, &id);
    let under = covered(&rt);
    let place = ability_place(&rt.state, under);
    let (read, _) = ability_read(&rt.state, under, place.as_ref());
    let list = read.list.expect("the list").to_vec();
    assert!(
        !under.abilities.holds_stale(&list),
        "forgotten under the cover"
    );
    let changes = under.abilities.changes(&read);
    assert_eq!(
        changes
            .iter()
            .map(|change| change.ability.as_str())
            .collect::<Vec<_>>(),
        [CONTACTS]
    );

    rt.update(|s, tx| s.close_dialog(tx.window_key()));
    wait_for(&mut rt, "what the new Calendar reads", |rt| {
        page_open(rt) && text(rt, "Reads: Work \u{b7} 1")
    });
    settle(&mut rt, 10);
    assert_eq!(reads_of(&calls, all), [2, 1, 1], "after");
    assert_eq!(note(&rt).as_deref(), Some("1 change"));
    assert!(!shows(&rt, &ability_key(CALENDAR, "lists")));
    assert_eq!(row(&rt, CALENDAR).check, Check::On);
    assert!(!row(&rt, CALENDAR).changed);
    assert_eq!(row(&rt, REMINDERS).check, Check::Off);
    assert!(!row(&rt, REMINDERS).changed);
    assert!(row(&rt, CONTACTS).changed);

    let _ = crate::gate::take_authorized();
    press(&mut rt, SAVE);
    wait_for(&mut rt, "Contacts' grant sent", |_| {
        !sent(&calls, Op::AbilityAccessGrant).is_empty()
    });
    settle(&mut rt, 3);
    let grants = sent(&calls, Op::AbilityAccessGrant);
    assert_eq!(grants.len(), 1);
    assert_eq!(grants[0]["ability"], CONTACTS);
    assert!(sent(&calls, Op::AbilityAccessRevoke).is_empty());
    assert_eq!(crate::gate::take_authorized().len(), 1);
}

/// Calendar's choices answer for 2.5.0 while its list says 1.0.0, and the
/// one read of the list that follows says 1.0.0 again. Its row says it
/// changed, keeps its saved grant checked, shows nothing it reads, and
/// may be turned off. Nothing more is read while the page stays open.
/// Opening the page again reads its choices once afresh; while they still
/// differ the row says so again, and once they match it shows what
/// Calendar reads. No grant is sent.
#[test]
fn a_mismatch_the_refresh_doesnt_settle_says_it_changed_until_the_page_opens_again() {
    let (mut rt, _, calls, _, choosing) = stand_in("list.granted", "choices.granted", "grant");
    choices_at(&choosing, "2.5.0");
    open_page(&mut rt);
    wait_for(&mut rt, "why Calendar shows no choices", |rt| {
        text(rt, CHANGED)
    });
    settle(&mut rt, 20);
    assert_eq!(reads_of(&calls, [CALENDAR]), [1]);
    assert_eq!(lists_read(&calls), 2, "the list read once more, no more");
    let calendar = row(&rt, CALENDAR);
    assert_eq!((calendar.check, calendar.checkable), (Check::On, true));
    assert_eq!((&calendar.reads, &calendar.lists), (&None, &None));
    assert!(!text(&rt, "Reads: Work \u{b7} 1"));
    space(&mut rt, ability_key(CALENDAR, "check"));
    wait_for(&mut rt, "one change", |rt| {
        note(rt).as_deref() == Some("1 change")
    });
    assert!(
        !text(&rt, CHANGED),
        "a turned-off grant doesn't ask to check"
    );
    space(&mut rt, ability_key(CALENDAR, "check"));
    wait_for(&mut rt, "no change", |rt| note(rt).is_none());
    assert!(text(&rt, CHANGED));
    settle(&mut rt, 20);
    assert_eq!(
        reads_of(&calls, [CALENDAR]),
        [1],
        "no retry while it stays open"
    );

    close_page(&mut rt);
    open_page(&mut rt);
    wait_for(&mut rt, "Calendar's choices read again", |_| {
        reads_of(&calls, [CALENDAR]) == [2]
    });
    wait_for(&mut rt, "why Calendar shows no choices", |rt| {
        text(rt, CHANGED)
    });
    settle(&mut rt, 20);
    assert_eq!(reads_of(&calls, [CALENDAR]), [2]);
    assert_eq!(lists_read(&calls), 4);

    choices_at(&choosing, "1.0.0");
    close_page(&mut rt);
    open_page(&mut rt);
    wait_for(&mut rt, "what Calendar reads", |rt| {
        text(rt, "Reads: Work \u{b7} 1")
    });
    settle(&mut rt, 10);
    assert!(!text(&rt, CHANGED));
    assert_eq!(reads_of(&calls, [CALENDAR]), [3]);
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
}

/// Calendar's choices answer for 2.5.0 while its list says 1.0.0; the one
/// read of the list that follows gives 2.5.0, a replacement, so its saved
/// grant reads afresh, and that read races another change, answering for
/// 3.0.0. The row says Calendar changed, and the page reads neither the
/// list nor the choices again while it stays open, even as the list moves
/// on.
#[test]
fn the_read_after_a_replacement_racing_another_change_ends_the_round() {
    let (mut rt, _, calls, listing, choosing) =
        stand_in("list.granted", "choices.granted", "grant");
    let first = listing.borrow().clone();
    relist(&listing, &[CALENDAR], at("2.5.0"));
    let replaced = std::mem::replace(&mut *listing.borrow_mut(), first);
    choices_at(&choosing, "3.0.0");
    let racing = choosing.borrow().clone();
    choices_at(&choosing, "2.5.0");
    // After each kind's first answer, the next answer changes: the list's
    // second read gives 2.5.0, and the choices' second read gives 3.0.0.
    let (list_next, choices_next) = (listing.clone(), choosing.clone());
    let mut next_list = Some(replaced);
    let mut next_choices = Some(racing);
    rt.update(move |s, _| {
        let mut answer = s.data.agent_dialogs.calls.take().expect("the stand-in");
        s.data.agent_dialogs.calls = Some(Box::new(move |op, params| {
            let answered = answer(op, params);
            let next = match op {
                Op::AbilityAccessList => next_list.take().map(|next| (&list_next, next)),
                Op::AbilityAccessChoices => next_choices.take().map(|next| (&choices_next, next)),
                _ => None,
            };
            if let Some((held, next)) = next {
                *held.borrow_mut() = next;
            }
            answered
        }));
    });
    open_page(&mut rt);
    wait_for(&mut rt, "why Calendar shows no choices", |rt| {
        text(rt, CHANGED)
    });
    settle(&mut rt, 20);
    assert_eq!(reads_of(&calls, [CALENDAR]), [2]);
    assert_eq!(lists_read(&calls), 2);
    assert!(row(&rt, CALENDAR).line.contains("version 2.5.0"));
    assert!(row(&rt, CALENDAR).checkable);

    relist(&listing, &[CALENDAR], at("3.0.0"));
    settle(&mut rt, 20);
    assert_eq!(
        reads_of(&calls, [CALENDAR]),
        [2],
        "nothing more read on its own"
    );
    assert_eq!(lists_read(&calls), 2);
    assert!(sent(&calls, Op::AbilityAccessGrant).is_empty());
}
