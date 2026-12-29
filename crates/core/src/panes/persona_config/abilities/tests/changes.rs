//! Letting an Alfonso make changes: the tick, what Save sends and when it
//! asks for the check, against each save recorded in
//! `fixtures/ability-changes-v1-1223d-pretag`.

use super::batch::{self, choices_for, under};
use super::*;
use crate::wire::Op;
use crate::wire::ability_access::{GrantResult, Switched, granted_items, listing, switch_answer};

const HOME_LIST: &str = "sf49a141ebf740b89576bb51b";
const LIST_DIGEST: &str = "sha256:f748c13841eb8418d14ee59627008a50039d5620b7ac3b2b5d4b884b72aa249a";

fn sample(file: &str, case: &str) -> Value {
    let all: Vec<Value> = serde_json::from_str(file).unwrap();
    all.into_iter()
        .find(|sample| sample["case"] == case)
        .unwrap_or_else(|| panic!("no sample {case}"))
}

/// The abilities of the recorded list `case`.
fn list_of(case: &str) -> Vec<Ability> {
    let sample = sample(
        fixture!("ability-changes-v1-1223d-pretag/settings-list.json"),
        case,
    );
    let listed = listing(&serde_json::to_vec(&sample["reply"]).unwrap()).unwrap();
    assert_eq!(listed.grant_items, GrantItems::Max(16));
    listed.abilities
}

fn save(case: &str) -> Value {
    sample(
        fixture!("ability-changes-v1-1223d-pretag/settings-save.json"),
        case,
    )
}

fn reply(save: &Value) -> Vec<u8> {
    serde_json::to_vec(&save["reply"]).unwrap()
}

/// What Calendar, which reads Work · 1, and Reminders may reach.
fn held() -> BTreeMap<String, ChoicesRead> {
    let lists = choices_for(REMINDERS, "Reminders", "list", HOME_LIST, LIST_DIGEST);
    BTreeMap::from([
        (CALENDAR.to_owned(), ChoicesRead::Read(choices("granted"))),
        (REMINDERS.to_owned(), ChoicesRead::Read(lists)),
    ])
}

fn drawn(draft: &Abilities, read: &Read<'_>, id: &str) -> AbilityRow {
    rows(&section(read, draft))
        .iter()
        .find(|row| row.ability == id)
        .unwrap()
        .clone()
}

/// What Save would send over `read` for the recorded `save`: exactly its
/// request, naming the check only where the person was asked to confirm.
fn sends(draft: &Abilities, read: &Read<'_>, save: &Value) -> Vec<Change> {
    let calls = draft.calls(read).unwrap();
    let [call] = &calls[..] else {
        panic!("one call: {calls:?}")
    };
    assert_eq!(call.request(AGENT).params(), &save["request"]["params"]);
    let pending = draft.pending(read);
    assert_eq!(pending.checks, save.get("confirmation").is_some());
    let label = if pending.checks {
        "Verify it\u{2019}s you to save"
    } else {
        "Save"
    };
    assert_eq!(save_label(&pending), label);
    call.changes().to_vec()
}

#[test]
fn turning_changes_on_alone_asks_for_the_check() {
    let (list, held) = (list_of("reading only"), held());
    let read = read(&list, &held);
    let mut draft = Abilities::new();
    let before = drawn(&draft, &read, CALENDAR);
    let tick = before
        .changes
        .as_ref()
        .expect("a tick under Calendar, which is on");
    assert!(!tick.on && tick.checkable);
    assert!(before.line().ends_with("Reads your calendars."));

    assert!(draft.toggle_changes(&list, CALENDAR));
    let ticked = drawn(&draft, &read, CALENDAR);
    assert!(ticked.changes.as_ref().unwrap().on && ticked.changed);
    assert!(
        ticked.line().ends_with("Reads your calendars."),
        "the line says what is saved, not what is ticked"
    );
    let save = save("only turns changes on");
    let changes = sends(&draft, &read, &save);
    draft.start(&changes);
    let Ok(Switched::Granted { changes: may }) =
        switch_answer(Op::AbilityAccessGrant, Ok(reply(&save)))
    else {
        panic!("saved")
    };
    let finished = draft.granted_after(&changes[0], Some(may), 1).unwrap();
    assert!(finished.done);
    // The list read before the answer still says reading only.
    let after = drawn(&draft, &read, CALENDAR);
    assert!(after.changes.as_ref().unwrap().on && !after.changed);
    assert_eq!(after.refused, None);
    assert!(after.line().ends_with("Reads and changes your calendars."));
    assert!(draft.changes(&read).is_empty());
    // A list read after the answer is what counts from then on.
    assert!(draft.listed(2));
    assert!(!drawn(&draft, &read, CALENDAR).changes.unwrap().on);
}

#[test]
fn turning_changes_off_alone_asks_nobody() {
    let (list, held) = (list_of("changes on"), held());
    let read = read(&list, &held);
    let mut draft = Abilities::new();
    let line = drawn(&draft, &read, CALENDAR).line();
    assert!(line.ends_with("Reads and changes your calendars."));
    assert!(draft.toggle_changes(&list, CALENDAR));
    assert_eq!(drawn(&draft, &read, CALENDAR).line(), line, "until saved");
    let save = save("only turns changes off");
    let changes = sends(&draft, &read, &save);
    draft.start(&changes);
    let finished = draft.granted_after(&changes[0], Some(false), 1).unwrap();
    assert!(finished.done, "what was asked for");
    assert_eq!(drawn(&draft, &read, CALENDAR).refused, None);
    // Ticked back before Save, nothing is left to send.
    let mut undone = Abilities::new();
    assert!(undone.toggle_changes(&list, CALENDAR));
    assert!(undone.toggle_changes(&list, CALENDAR));
    assert_eq!(undone.pending(&read), AbilitySave::default());
}

#[test]
fn a_batch_asks_when_one_item_gives_something() {
    let (list, held) = (list_of("reading only"), held());
    let read = under(&list, &held, GrantItems::Max(16));
    let mut draft = Abilities::new();
    assert!(draft.toggle_changes(&list, CALENDAR));
    assert!(draft.toggle(&list, REMINDERS));
    let tick = drawn(&draft, &read, REMINDERS).changes.unwrap();
    assert!(!tick.on, "one just turned on starts for reading alone");
    let lists = batch::read_ref(&held, REMINDERS);
    assert!(draft.pick(&list, REMINDERS, lists, "list", HOME_LIST));
    let save = save("a mixed batch");
    let changes = sends(&draft, &read, &save);
    let named = [CALENDAR, REMINDERS];
    assert_eq!(
        granted_items(&named, &reply(&save)),
        GrantResult::Granted(vec![Some(true), Some(false)])
    );
    draft.start(&changes);
    assert!(
        draft
            .granted_after(&changes[0], Some(true), 1)
            .unwrap()
            .done
    );
    assert!(
        draft
            .granted_after(&changes[1], Some(false), 1)
            .unwrap()
            .done
    );

    // Taking away alone asks nobody, and beside giving it still asks.
    let mut both = list_of("changes on");
    both[2].state = State::Granted;
    let mut lists = lists.clone();
    let saved = Selections::from([("list".to_owned(), vec![HOME_LIST.to_owned()])]);
    lists.picks = Some(saved);
    let mut held = held.clone();
    held.insert(REMINDERS.to_owned(), ChoicesRead::Read(lists));
    let read = under(&both, &held, GrantItems::Max(16));
    let mut draft = Abilities::new();
    assert!(draft.toggle_changes(&both, CALENDAR));
    assert!(!draft.pending(&read).checks);
    assert!(draft.toggle_changes(&both, REMINDERS));
    let pending = draft.pending(&read);
    assert_eq!((pending.changes, pending.checks), (2, true));
}

/// A list that says nothing of changes, as a page sees it while the app
/// doesn't offer them, gives a grant without them. While changes are on, the
/// service refuses it before asking anybody, and choosing again can't help.
#[test]
fn a_save_that_knows_nothing_of_changes_is_refused_and_says_to_update() {
    let mut list = list_of("changes on");
    for row in &mut list {
        row.changes = None;
    }
    let held = held();
    let read = read(&list, &held);
    let mut draft = Abilities::new();
    assert_eq!(drawn(&draft, &read, CALENDAR).changes, None);
    assert!(!draft.toggle_changes(&list, CALENDAR));
    let calendar = batch::read_ref(&held, CALENDAR);
    assert!(draft.show_lists(&list, CALENDAR));
    assert!(draft.pick(&list, CALENDAR, calendar, "calendar", WORK_2));
    assert!(draft.pick(&list, CALENDAR, calendar, "calendar", WORK_1));
    let save = save("an older client saves while changes are on");
    let calls = draft.calls(&read).unwrap();
    assert_eq!(calls[0].request(AGENT).params(), &save["request"]["params"]);
    assert!(draft.pending(&read).checks, "as before there were changes");
    let changes = calls[0].changes().to_vec();
    draft.start(&changes);
    let refused = switch_answer(Op::AbilityAccessGrant, Ok(reply(&save))).unwrap_err();
    draft.finish_after(&changes[0], Err(refused.clone()), 1);
    let words = "This version of Alfonso can\u{2019}t change an ability that is allowed to make \
                 changes. Update Alfonso.";
    assert_eq!(
        drawn(&draft, &read, CALENDAR).refused,
        Some(format!("Calendar keeps its previous settings. {words}"))
    );
    assert_eq!(
        batch_refusal_words(&refused, None, Place::Here),
        format!("Nothing was saved. {words}")
    );
}

/// The access was saved without the changes asked for: the ability is on for
/// reading, its tick is off again, and the row says so until the person
/// changes something there or a list says the changes are on.
#[test]
fn an_access_saved_without_its_changes_says_so() {
    let held = held();
    for (case, off) in [("reading only", false), ("supported without a grant", true)] {
        let list = list_of(case);
        let read = read(&list, &held);
        let mut draft = Abilities::new();
        if off {
            assert!(draft.toggle(&list, CALENDAR));
        }
        assert!(draft.toggle_changes(&list, CALENDAR));
        let save = save("the access is saved but changes stay off");
        let changes = sends(&draft, &read, &save);
        draft.start(&changes);
        let Ok(Switched::Granted { changes: may }) =
            switch_answer(Op::AbilityAccessGrant, Ok(reply(&save)))
        else {
            panic!("saved")
        };
        let finished = draft.granted_after(&changes[0], Some(may), 1).unwrap();
        assert_eq!((finished.done, finished.read_choices), (false, true));
        let row = drawn(&draft, &read, CALENDAR);
        assert_eq!(
            (row.check, row.changes.as_ref().unwrap().on),
            (Check::On, false)
        );
        assert_eq!(
            row.refused.as_deref(),
            Some("Calendar is on, but only for reading. Turn changes on again to try once more.")
        );
        assert!(row.line().ends_with("Reads your calendars."));
        assert!(draft.changes(&read).is_empty(), "nothing is sent again");
        assert!(draft.listed(2));
        let since = list_of("changes on");
        let read = under(&since, &held, GrantItems::Max(16));
        assert_eq!(drawn(&draft, &read, CALENDAR).refused, None);
        assert!(draft.toggle_changes(&list_of("reading only"), CALENDAR));
        assert!(draft.refused.is_empty(), "a new press starts over");
    }
}

/// Only what isn't saved yet is given, whichever way round the picks stand.
#[test]
fn a_save_gives_only_what_isnt_saved_yet() {
    let picks = |ids: &[&str]| {
        let ids = ids.iter().map(|id| (*id).to_owned()).collect();
        Selections::from([("calendar".to_owned(), ids)])
    };
    let both = picks(&[WORK_1, WORK_2]);
    for (saved, could, wants, changes, given) in [
        (Some(&both), true, picks(&[WORK_1]), true, false),
        (Some(&both), true, picks(&[WORK_2, WORK_1]), true, false),
        (Some(&both), false, picks(&[WORK_1]), true, true),
        (Some(&both), true, picks(&[WORK_1, "new"]), false, true),
        (
            Some(&Selections::new()),
            true,
            picks(&[WORK_1]),
            false,
            true,
        ),
        (None, false, picks(&[WORK_1]), false, true),
    ] {
        assert_eq!(gives(saved, could, &wants, changes), given, "{wants:?}");
    }
}

/// Picking less on an ability that is on takes away, so it asks nobody, and
/// leaves its changes as they are; picking one more gives.
#[test]
fn picking_less_asks_nobody_where_changes_can_be_kept() {
    let (mut held, list) = (held(), list_of("changes on"));
    let mut two = choices("granted");
    let ids = vec![WORK_1.to_owned(), WORK_2.to_owned()];
    two.picks = Some(Selections::from([("calendar".to_owned(), ids)]));
    held.insert(CALENDAR.to_owned(), ChoicesRead::Read(two.clone()));
    let read = read(&list, &held);
    let mut draft = Abilities::new();
    assert!(draft.show_lists(&list, CALENDAR));
    assert!(draft.pick(&list, CALENDAR, &two, "calendar", WORK_2));
    let pending = draft.pending(&read);
    assert_eq!((pending.changes, pending.checks), (1, false));
    let changes = draft.changes(&read);
    let item = changes[0].item().unwrap();
    assert_eq!((item.changes, item.picks), (Some(true), &one(WORK_1)));
}

/// Each names what the person picked for it, and the Alfonso. A row that is
/// off, can't run or whose computer can't keep the permission has no tick.
#[test]
fn the_tick_says_where_changes_are_made_and_shows_only_under_an_on_ability() {
    let mut list = list_of("supported without a grant");
    let held = BTreeMap::new();
    let draft = Abilities::new();
    let shown = section(&read(&list, &held), &draft);
    assert!(rows(&shown).iter().all(|row| row.changes.is_none()));
    for row in &mut list {
        row.state = State::Granted;
    }
    let read_now = read(&list, &held);
    for (id, title, picked) in [
        (CALENDAR, "Calendar", "calendars"),
        (CONTACTS, "Contacts", "contacts"),
        (REMINDERS, "Reminders", "lists"),
    ] {
        let tick = drawn(&draft, &read_now, id).changes.unwrap();
        assert_eq!(
            tick.detail,
            format!(
                "Only in the {picked} you picked. Clio asks first, unless you allowed that kind \
                 of change before."
            )
        );
        assert_eq!(tick.label, format!("{title}: it can make changes"));
    }
    list[0].unavailable = Some(Unavailable::AbilityChanged);
    let gone = read(&list, &held);
    assert_eq!(drawn(&draft, &gone, CALENDAR).changes, None);
    assert!(!Abilities::new().toggle_changes(&list, CALENDAR));
    let unsupported = list_of("unsupported");
    let mut draft = Abilities::new();
    assert!(draft.toggle(&unsupported, CALENDAR));
    assert_eq!(
        drawn(&draft, &read(&unsupported, &held), CALENDAR).changes,
        None
    );
}

/// The tick waits for the choices, which its grant names, and a refusal of
/// them says why it can't be saved. It goes with the ability's own tick, and
/// with a version that was replaced.
#[test]
fn a_tick_for_changes_waits_for_the_choices_and_goes_with_its_ability() {
    let list = list_of("reading only");
    let mut draft = Abilities::new();
    assert!(draft.toggle_changes(&list, CALENDAR));
    let none = BTreeMap::new();
    let pending = draft.pending(&read(&list, &none));
    assert_eq!(pending.waiting, Some(reading("Calendar")));
    let refused = BTreeMap::from([(
        CALENDAR.to_owned(),
        ChoicesRead::Refused(Refusal::SourceMissing {
            reader: None,
            remedy: None,
        }),
    )]);
    let refused = read(&list, &refused);
    assert_eq!(
        drawn(&draft, &refused, CALENDAR).refused.as_deref(),
        Some("Calendar keeps its previous settings: what it reads isn\u{2019}t on mac-garden.")
    );
    assert_eq!(drawn(&Abilities::new(), &refused, CALENDAR).refused, None);

    let mut newer = list.clone();
    newer[0].version = "2.0.0".into();
    assert!(draft.holds_stale(&newer));
    let mut replaced = draft.clone();
    assert!(replaced.forget_stale(&newer));
    assert_eq!(replaced, Abilities::new());
    let mut stopped = list.clone();
    stopped[0].unavailable = Some(Unavailable::AbilityChanged);
    assert!(draft.clone().forget_stale(&stopped));

    assert!(draft.toggle(&list, CALENDAR) && draft.toggle(&list, CALENDAR));
    assert!(draft.wanted_changes.is_empty());
}

/// After a lost answer, a list that has the changes as asked, where they
/// weren't before, says the grant was saved; one that has them as before says
/// nothing of it, since the access may have been saved without them.
#[test]
fn a_list_can_confirm_changes_turned_on_or_off() {
    let held = held();
    for (before, after) in [
        ("reading only", "changes on"),
        ("changes on", "reading only"),
    ] {
        let list = list_of(before);
        let mut draft = Abilities::new();
        assert!(draft.toggle_changes(&list, CALENDAR));
        let changes = draft.changes(&under(&list, &held, GrantItems::Max(16)));
        let sent = draft.batch_before(&changes, &list).unwrap();
        assert_eq!(
            sent.checked(Some(&list_of(after))),
            Checked::Saved(vec![Some(after == "changes on")])
        );
        assert_eq!(sent.checked(Some(&list)), Checked::Unknown);
    }
}
