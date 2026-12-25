use alfonso_core::wire::ability_access::Unavailable;

use super::*;
use crate::dialog::persona_config::ability_scenes::{CALENDAR, reply};

const CONTACTS: &str = "@cortexkit/ability-contacts";

fn list(name: &str) -> Vec<Ability> {
    abilities_wire::listed(reply(name).as_bytes()).expect("the pinned list")
}

fn choices() -> abilities_wire::Choices {
    abilities_wire::chosen(reply("choices.granted").as_bytes()).expect("the pinned choices")
}

#[test]
fn a_new_available_version_needs_its_own_choices_even_without_a_gap() {
    let mut list = list("list.granted");
    let mut held = Followed::due();
    let mut last = 0;
    land_abilities(&mut held, AccessAt::Here, Ok(list.clone()));
    assert_eq!(start(&mut held, &mut last), [(CALENDAR.to_owned(), 1)]);
    assert!(land_choices(&mut held, CALENDAR, 1, Ok(choices())));
    assert!(start(&mut held, &mut last).is_empty());

    let item = list
        .iter_mut()
        .find(|item| item.ability == CALENDAR)
        .unwrap();
    assert_ne!(item.version, "2.5.0");
    item.version = "2.5.0".into();
    assert!(land_abilities(&mut held, AccessAt::Here, Ok(list)));
    assert!(
        !held.choices.contains_key(CALENDAR),
        "the new version still shows the old choices"
    );
    assert_eq!(start(&mut held, &mut last), [(CALENDAR.to_owned(), 2)]);
}

/// `list` as a later read gives it, with each of `ids` unable to run.
fn stopped(list: &[Ability], ids: &[&str]) -> Vec<Ability> {
    list.iter()
        .cloned()
        .map(|mut ability| {
            if ids.contains(&ability.ability.as_str()) {
                ability.unavailable = Some(Unavailable::AbilityChanged);
            }
            ability
        })
        .collect()
}

/// `list` as a later read gives it, without each of `ids`.
fn without(list: &[Ability], ids: &[&str]) -> Vec<Ability> {
    list.iter()
        .filter(|ability| !ids.contains(&ability.ability.as_str()))
        .cloned()
        .collect()
}

/// Starts the reads of choices a poll would start for `followed`, as the
/// poll does, numbering them on from `last`, and gives each with its
/// number.
fn start(followed: &mut Followed, last: &mut u64) -> Vec<(String, u64)> {
    choices_to_read(followed)
        .into_iter()
        .map(|ability| {
            *last += 1;
            followed.choices_due.remove(&ability);
            followed.choices_in_flight.insert(ability.clone(), *last);
            (ability, *last)
        })
        .collect()
}

/// A read of a saved grant's choices is on its way when a list says the
/// ability stopped running, and another that it runs again. A fresh read
/// starts at once; the old answer, whichever lands first, is dropped, and
/// only the fresh one counts.
#[test]
fn an_answer_from_before_an_ability_stopped_running_is_dropped_after_it_runs_again() {
    let granted = list("list.granted");
    let mut followed = Followed::due();
    let mut last = 0;
    land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
    assert_eq!(start(&mut followed, &mut last), [(CALENDAR.to_owned(), 1)]);
    land_abilities(
        &mut followed,
        AccessAt::Here,
        Ok(stopped(&granted, &[CALENDAR])),
    );
    assert!(
        start(&mut followed, &mut last).is_empty(),
        "none while it can't run"
    );
    land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
    assert_eq!(start(&mut followed, &mut last), [(CALENDAR.to_owned(), 2)]);
    assert!(!land_choices(&mut followed, CALENDAR, 1, Ok(choices())));
    assert!(
        !followed.choices.contains_key(CALENDAR),
        "the old version's answer doesn't land"
    );
    assert!(land_choices(&mut followed, CALENDAR, 2, Ok(choices())));
    assert!(matches!(
        followed.choices.get(CALENDAR),
        Some(ChoicesRead::Read(_))
    ));
    assert!(
        !land_choices(&mut followed, CALENDAR, 1, Ok(choices())),
        "nor does it after the fresh one"
    );
    assert!(
        start(&mut followed, &mut last).is_empty(),
        "one fresh read, no more"
    );
}

/// Choices read for a saved grant and for a ticked ability are forgotten,
/// with a read of them due, when a list says they stopped running or no
/// longer names them; a failed read of the list forgets nothing. Nothing
/// is read for them meanwhile, and when they are listed as running again
/// only the saved grant's choices are read.
#[test]
fn choices_are_forgotten_when_a_row_stops_running_or_goes_and_only_a_grant_reads_again() {
    let granted = list("list.granted");
    let both = [CALENDAR, CONTACTS];
    for (how, gone) in [
        ("stopped", stopped(&granted, &both)),
        ("gone", without(&granted, &both)),
    ] {
        let mut followed = Followed::due();
        let mut last = 0;
        land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
        for (ability, number) in start(&mut followed, &mut last) {
            land_choices(&mut followed, &ability, number, Ok(choices()));
        }
        followed
            .choices
            .insert(CONTACTS.to_owned(), ChoicesRead::Read(choices()));
        followed.choices_due.insert(CONTACTS.to_owned());
        land_abilities(
            &mut followed,
            AccessAt::Here,
            Err::<Listing, _>("Browser and Computer Use didn't answer.".into()),
        );
        assert_eq!(followed.choices.len(), 2, "{how}");
        assert_eq!(
            choices_to_read(&followed),
            BTreeSet::from([CONTACTS.to_owned()])
        );

        land_abilities(&mut followed, AccessAt::Here, Ok(gone));
        assert!(followed.choices.is_empty(), "{how}");
        assert!(choices_to_read(&followed).is_empty(), "{how}");
        assert!(
            !readable(&followed, CONTACTS),
            "{how}: a tick reads nothing"
        );

        land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
        assert_eq!(
            choices_to_read(&followed),
            BTreeSet::from([CALENDAR.to_owned()]),
            "{how}: only the saved grant reads again"
        );
    }
}

/// `list` as a later read gives it, with each of `ids` at `version`.
fn at(list: &[Ability], ids: &[&str], version: &str) -> Vec<Ability> {
    list.iter()
        .cloned()
        .map(|mut ability| {
            if ids.contains(&ability.ability.as_str()) {
                ability.version = version.to_owned();
            }
            ability
        })
        .collect()
}

/// The pinned choices, answering for `version`, or naming none.
fn choices_at(version: Option<&str>) -> abilities_wire::Choices {
    abilities_wire::Choices {
        version: version.map(str::to_owned),
        ..choices()
    }
}

/// Calendar's saved grant has a read of its choices on its way when a
/// list gives it at 2.5.0, with no list between saying it was being
/// replaced. A fresh read starts; the old version's answer, landing before
/// or after it, is dropped, and only the fresh one shows.
#[test]
fn old_choices_finishing_late_after_a_direct_version_change_are_dropped() {
    let granted = list("list.granted");
    let mut followed = Followed::due();
    let mut last = 0;
    land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
    assert_eq!(start(&mut followed, &mut last), [(CALENDAR.to_owned(), 1)]);
    land_abilities(
        &mut followed,
        AccessAt::Here,
        Ok(at(&granted, &[CALENDAR], "2.5.0")),
    );
    assert_eq!(start(&mut followed, &mut last), [(CALENDAR.to_owned(), 2)]);
    assert!(!land_choices(
        &mut followed,
        CALENDAR,
        1,
        Ok(choices_at(Some("1.0.0")))
    ));
    assert!(!followed.choices.contains_key(CALENDAR));
    assert!(land_choices(
        &mut followed,
        CALENDAR,
        2,
        Ok(choices_at(Some("2.5.0")))
    ));
    assert!(!land_choices(
        &mut followed,
        CALENDAR,
        1,
        Ok(choices_at(Some("1.0.0")))
    ));
    assert_eq!(
        followed.choices.get(CALENDAR),
        Some(&ChoicesRead::Read(choices_at(Some("2.5.0"))))
    );
    assert!(start(&mut followed, &mut last).is_empty());
}

/// Choices answering for 2.5.0 while the list gives 1.0.0 are not shown:
/// one read of the list is made due, and no choices are read meanwhile.
/// When that read gives 1.0.0 again, the row is left saying the ability
/// changed, and nothing more is read by itself, list or choices.
#[test]
fn a_mismatched_answer_reads_the_list_once_and_then_says_it_changed() {
    let granted = list("list.granted");
    let mut followed = Followed::due();
    let mut last = 0;
    land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
    followed.abilities_due = false;
    let &[(_, number)] = start(&mut followed, &mut last).as_slice() else {
        panic!("one read of Calendar's choices");
    };
    assert!(land_choices(
        &mut followed,
        CALENDAR,
        number,
        Ok(choices_at(Some("2.5.0")))
    ));
    assert!(!followed.choices.contains_key(CALENDAR), "never shown");
    assert!(followed.abilities_due, "the list is read again");
    assert!(start(&mut followed, &mut last).is_empty());

    followed.abilities_due = false;
    followed.abilities_in_flight = true;
    assert!(land_abilities(
        &mut followed,
        AccessAt::Here,
        Ok(granted.clone())
    ));
    assert_eq!(followed.choices.get(CALENDAR), Some(&ChoicesRead::Outdated));
    assert!(!followed.abilities_due);
    assert!(start(&mut followed, &mut last).is_empty());
    land_abilities(&mut followed, AccessAt::Here, Ok(granted));
    assert!(!followed.abilities_due);
    assert!(start(&mut followed, &mut last).is_empty(), "no retry");
}

#[test]
fn a_refresh_that_reports_another_version_retires_the_previous_choices_at_once() {
    let granted = list("list.granted");
    let mut held = Followed::due();
    let mut last = 0;
    land_abilities(&mut held, AccessAt::Here, Ok(granted.clone()));
    assert_eq!(start(&mut held, &mut last), [(CALENDAR.to_owned(), 1)]);
    assert!(land_choices(&mut held, CALENDAR, 1, Ok(choices())));
    assert!(matches!(
        held.choices.get(CALENDAR),
        Some(ChoicesRead::Read(_))
    ));

    // Reopening the page refreshes choices it already showed. A third
    // read may be queued while the second one is still on its way.
    held.choices_due.insert(CALENDAR.to_owned());
    assert_eq!(start(&mut held, &mut last), [(CALENDAR.to_owned(), 2)]);
    held.choices_due.insert(CALENDAR.to_owned());
    held.abilities_due = false;
    assert!(land_choices(
        &mut held,
        CALENDAR,
        2,
        Ok(choices_at(Some("2.5.0")))
    ));
    assert!(
        !held.choices.contains_key(CALENDAR),
        "the old choices remained on the page during the version check"
    );
    assert!(held.abilities_due);
    assert!(start(&mut held, &mut last).is_empty());

    held.abilities_due = false;
    assert!(land_abilities(&mut held, AccessAt::Here, Ok(granted)));
    assert_eq!(held.choices.get(CALENDAR), Some(&ChoicesRead::Outdated));
    assert!(
        start(&mut held, &mut last).is_empty(),
        "the superseded request ran after the check"
    );
}

/// A read of the list already on its way when the mismatched choices
/// answer may predate them, so it settles nothing; the read after it
/// does. A failed read of the list settles it too, as changed.
#[test]
fn only_a_list_read_made_after_the_mismatch_settles_it() {
    let granted = list("list.granted");
    for second in [
        Ok(granted.clone()),
        Err("Browser and Computer Use didn't answer.".to_owned()),
    ] {
        let mut followed = Followed::due();
        let mut last = 0;
        land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
        let &[(_, number)] = start(&mut followed, &mut last).as_slice() else {
            panic!("one read of Calendar's choices");
        };
        followed.abilities_in_flight = true;
        land_choices(
            &mut followed,
            CALENDAR,
            number,
            Ok(choices_at(Some("2.5.0"))),
        );
        land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
        assert!(!followed.choices.contains_key(CALENDAR), "not yet");
        assert!(start(&mut followed, &mut last).is_empty());
        land_abilities(&mut followed, AccessAt::Here, second);
        assert_eq!(followed.choices.get(CALENDAR), Some(&ChoicesRead::Outdated));
    }
}

/// The mismatch's read of the list gives 2.5.0, a replacement, so the
/// saved grant reads afresh; that read races another change and answers
/// for 3.0.0. The row says the ability changed at once, with no further
/// read of the list. The person asking again allows one more round.
#[test]
fn the_read_after_a_replacement_racing_another_change_ends_the_round() {
    let granted = list("list.granted");
    let replaced = at(&granted, &[CALENDAR], "2.5.0");
    let mut followed = Followed::due();
    let mut last = 0;
    land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
    let &[(_, first)] = start(&mut followed, &mut last).as_slice() else {
        panic!("one read of Calendar's choices");
    };
    land_choices(
        &mut followed,
        CALENDAR,
        first,
        Ok(choices_at(Some("2.5.0"))),
    );
    followed.abilities_due = false;
    land_abilities(&mut followed, AccessAt::Here, Ok(replaced.clone()));
    let &[(_, second)] = start(&mut followed, &mut last).as_slice() else {
        panic!("one fresh read after the replacement");
    };
    assert!(land_choices(
        &mut followed,
        CALENDAR,
        second,
        Ok(choices_at(Some("3.0.0")))
    ));
    assert_eq!(followed.choices.get(CALENDAR), Some(&ChoicesRead::Outdated));
    assert!(!followed.abilities_due, "no second round");
    assert!(start(&mut followed, &mut last).is_empty());

    // The person ticking it again, or opening the page, asks afresh.
    followed.rechecked.clear();
    followed.choices_due.insert(CALENDAR.to_owned());
    let &[(_, third)] = start(&mut followed, &mut last).as_slice() else {
        panic!("the read the person asked for");
    };
    land_choices(
        &mut followed,
        CALENDAR,
        third,
        Ok(choices_at(Some("3.0.0"))),
    );
    assert!(followed.abilities_due, "one more round");
}

/// Choices that name no version, as recorded replies may, are taken as
/// the list's.
#[test]
fn choices_naming_no_version_are_taken_as_the_lists() {
    let granted = at(&list("list.granted"), &[CALENDAR], "2.5.0");
    let mut followed = Followed::due();
    let mut last = 0;
    land_abilities(&mut followed, AccessAt::Here, Ok(granted));
    followed.abilities_due = false;
    let &[(_, number)] = start(&mut followed, &mut last).as_slice() else {
        panic!("one read of Calendar's choices");
    };
    assert!(land_choices(
        &mut followed,
        CALENDAR,
        number,
        Ok(choices_at(None))
    ));
    assert_eq!(
        followed.choices.get(CALENDAR),
        Some(&ChoicesRead::Read(choices_at(None)))
    );
    assert!(!followed.abilities_due);
}

/// The paired computer `computer`'s abilities, as its link numbered `link`
/// and the offers with receipt `offers` reach it.
fn paired(computer: &str, link: u64, offers: u64) -> AccessAt {
    AccessAt::Paired(PairedAccess {
        computer: computer.to_owned(),
        binding: 1,
        link,
        offers,
    })
}

/// A list read over another computer, link or set of offers is another
/// list, even when it names the same abilities: every choice read, asked
/// for or on its way over the one before is forgotten, an answer to a read
/// made over it never lands, and only what is on there is read afresh.
#[test]
fn a_list_from_another_place_starts_its_choices_afresh() {
    let granted = list("list.granted");
    let mut followed = Followed::due();
    let mut last = 0;
    land_abilities(&mut followed, AccessAt::Here, Ok(granted.clone()));
    assert_eq!(start(&mut followed, &mut last), [(CALENDAR.to_owned(), 1)]);
    assert!(land_choices(&mut followed, CALENDAR, 1, Ok(choices())));
    followed.choices_due.insert(CONTACTS.to_owned());

    let workshop = paired("workshop", 1, 1);
    assert!(land_abilities(
        &mut followed,
        workshop.clone(),
        Ok(granted.clone())
    ));
    assert_eq!(followed.abilities_at, Some(workshop));
    assert!(
        followed.choices.is_empty(),
        "this computer's choices came along"
    );
    assert_eq!(
        start(&mut followed, &mut last),
        [(CALENDAR.to_owned(), 2)],
        "the ticked ability's read came along"
    );
    // The same computer's offers replaced: the read on its way over the
    // earlier ones lands nowhere.
    assert!(land_abilities(
        &mut followed,
        paired("workshop", 1, 2),
        Ok(granted.clone())
    ));
    assert!(!land_choices(&mut followed, CALENDAR, 2, Ok(choices())));
    assert!(followed.choices.is_empty());
    assert_eq!(start(&mut followed, &mut last), [(CALENDAR.to_owned(), 3)]);
    // A failed read over a new link keeps the list and its choices for
    // the place it was read at, and says where it failed.
    assert!(land_choices(&mut followed, CALENDAR, 3, Ok(choices())));
    assert!(land_abilities(
        &mut followed,
        paired("workshop", 2, 3),
        Err::<Listing, _>("Browser and Computer Use didn't answer.".into())
    ));
    assert_eq!(followed.abilities_at, Some(paired("workshop", 1, 2)));
    assert_eq!(followed.abilities_failed_at, Some(paired("workshop", 2, 3)));
    assert_eq!(followed.choices.len(), 1);
}
