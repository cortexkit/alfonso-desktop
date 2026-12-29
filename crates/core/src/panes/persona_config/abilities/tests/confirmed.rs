//! An ability change Browser and Computer Use confirmed, while the page
//! still holds the list and the choices from before it: the ability stands
//! as confirmed and nothing is sent for it again, until a list and choices
//! read after the answer land. The page tells which are later by numbering
//! its reads as it starts them.

use super::batch::{edit_calendar, held, named, pretag_list, read_ref, turn_on_two, under};
use super::*;
use crate::panes::persona_config::Item;
use crate::wire::agent_configuration::{Refused, configuration};
use crate::wire::plugin_access::{self, Access};

/// The number of the last read started when an answer came.
const STARTED: u64 = 3;

type Held = BTreeMap<String, ChoicesRead>;

/// Calendar's choices with `name`'s picks, as last read.
fn calendar_only(name: &str) -> Held {
    BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices(name)))])
}

/// Presses Save for what the person changed.
fn send(draft: &mut Abilities, read: &Read<'_>) -> Vec<Change> {
    let changes = draft.changes(read);
    draft.start(&changes);
    changes
}

/// Browser and Computer Use says `change` was made.
fn confirm(draft: &mut Abilities, change: &Change) {
    let state = if change.on() {
        State::Granted
    } else {
        State::None
    };
    assert_eq!(
        draft.finish_after(change, Ok(state), STARTED),
        Some(Finished {
            done: true,
            read_choices: change.on(),
        })
    );
}

/// Calendar turned on to read Work · 1 and confirmed, over the list and
/// choices that have it off.
fn calendar_on(list: &[Ability], held: &Held) -> Abilities {
    let mut draft = Abilities::new();
    assert!(draft.toggle(list, CALENDAR));
    assert!(draft.pick(list, CALENDAR, read_ref(held, CALENDAR), "calendar", WORK_1));
    let sent = send(&mut draft, &read(list, held));
    assert_eq!(sent.len(), 1);
    confirm(&mut draft, &sent[0]);
    draft
}

fn drawn(draft: &Abilities, read: &Read<'_>, id: &str) -> AbilityRow {
    row_of(&section(read, draft), id).clone()
}

/// An ability that stands as it was saved: no wash, no open lists, no line
/// under it but what it reads.
fn settled(row: &AbilityRow, check: Check, reads: Option<&str>) {
    assert_eq!(
        (row.check, row.changed, row.reads.as_deref()),
        (check, false, reads)
    );
    assert_eq!((&row.lists, &row.note, &row.refused), (&None, &None, &None));
    assert!(row.checkable);
}

/// The calendars a grant names; none for a turn-off.
fn calendars(change: &Change) -> Option<&[String]> {
    match &change.kind {
        ChangeKind::Grant { picks, .. } => Some(&picks["calendar"]),
        ChangeKind::Revoke => None,
    }
}

/// One Save turns Contacts and Reminders on, each in a call of its own. One
/// is confirmed and the other refused, whichever answers first. The
/// confirmed one is over at once, though the list and its choices still say
/// it is off; the refused one keeps the person's choice, and only it is
/// sent again.
#[test]
fn a_confirmed_ability_is_over_before_the_list_shows_it() {
    let list = pretag_list();
    let held = held();
    let read = read(&list, &held);
    for (done, left) in [(CONTACTS, REMINDERS), (REMINDERS, CONTACTS)] {
        for order in [[done, left], [left, done]] {
            let what = format!("{done} confirmed, answers {order:?}");
            let mut draft = Abilities::new();
            turn_on_two(&mut draft, &list, &held);
            let sent = send(&mut draft, &read);
            assert_eq!(sent.len(), 2, "{what}");
            for id in order {
                assert!(draft.sending(), "{what}");
                let change = sent.iter().find(|change| change.ability == id).unwrap();
                if id == done {
                    confirm(&mut draft, change);
                } else {
                    draft.finish_after(change, Err(Refusal::NotSaved), STARTED);
                }
            }
            settled(&drawn(&draft, &read, done), Check::On, Some("Reads: Home"));
            assert!(drawn(&draft, &read, left).refused.is_some(), "{what}");
            // Calendar was on in the list, so two are on now.
            assert_eq!(section(&read, &draft).count.as_deref(), Some("2 of 3 on"));
            let pending = draft.pending(&read);
            assert_eq!((pending.changes, pending.sending), (1, false), "{what}");
            assert_eq!(named(&draft.calls(&read).unwrap()), [[left]], "{what}");
        }
    }
}

/// Every ability of a confirmed batch is over by itself. A batch refused
/// after that leaves each ability of the first as confirmed, those the
/// refusal names and those it doesn't, and says so of one that was on.
#[test]
fn a_batch_confirms_each_ability_and_a_refused_one_takes_nothing_back() {
    let list = pretag_list();
    let held = held();
    let read = under(&list, &held, GrantItems::Max(16));
    let mut draft = Abilities::new();
    turn_on_two(&mut draft, &list, &held);
    edit_calendar(&mut draft, &list, &held);
    let sent = send(&mut draft, &read);
    assert_eq!(sent.len(), 3);
    for change in &sent {
        confirm(&mut draft, change);
    }
    let both = "Reads: Work \u{b7} 1, Work \u{b7} 2";
    let stands = |draft: &Abilities| {
        settled(&drawn(draft, &read, CALENDAR), Check::On, Some(both));
        settled(
            &drawn(draft, &read, CONTACTS),
            Check::On,
            Some("Reads: Home"),
        );
    };
    stands(&draft);
    settled(
        &drawn(&draft, &read, REMINDERS),
        Check::On,
        Some("Reads: Home"),
    );
    assert_eq!(draft.pending(&read), AbilitySave::default());

    // Another Save changes what two of them reach.
    assert!(draft.show_lists(&list, CALENDAR));
    let calendar = read_ref(&held, CALENDAR);
    assert!(draft.pick(&list, CALENDAR, calendar, "calendar", WORK_2));
    let mut contacts = read_ref(&held, CONTACTS).clone();
    contacts.sections[0].options.push(card_option("g-work"));
    let mut wider = held.clone();
    wider.insert(CONTACTS.to_owned(), ChoicesRead::Read(contacts.clone()));
    let read_wider = under(&list, &wider, GrantItems::Max(16));
    assert!(draft.show_lists(&list, CONTACTS));
    assert!(draft.pick(&list, CONTACTS, &contacts, "group", "g-work"));
    let sent = send(&mut draft, &read_wider);
    assert_eq!(sent.len(), 2);
    draft.refuse_batch(&sent, &Refusal::NotSaved, &[CALENDAR.into()]);
    assert_eq!(
        drawn(&draft, &read_wider, CALENDAR).refused.as_deref(),
        Some(
            "Calendar keeps its previous settings: Browser and Computer Use couldn\u{2019}t save \
             the change. Try again."
        )
    );
    assert_eq!(
        draft.changes(&read_wider),
        sent,
        "the person's choices stay"
    );
    // Discard drops those choices, and shows what was confirmed.
    draft.discard();
    for (ability, reads) in [(CALENDAR, both), (CONTACTS, "Reads: Home")] {
        let row = drawn(&draft, &read, ability);
        assert_eq!((row.changed, row.reads.as_deref()), (false, Some(reads)));
        assert_eq!(row.refused, None);
    }
    assert_eq!(draft.pending(&read), AbilitySave::default());
}

fn card_option(id: &str) -> crate::wire::card_picks::PickOption {
    let mut option = read_ref(&held(), CONTACTS).sections[0].options[0].clone();
    option.id = id.to_owned();
    option.label = "Work".to_owned();
    option
}

/// A confirmed change of what an ability reads is what the next one is
/// compared with, whatever the older choices say: its lists open on it,
/// taking a pick back is one more grant, and picking it again is none.
#[test]
fn confirmed_picks_are_what_the_next_pick_changes() {
    let list = list(true);
    let held = calendar_only("granted");
    let read = read(&list, &held);
    let older = read_ref(&held, CALENDAR);
    let mut draft = Abilities::new();
    edit_calendar(&mut draft, &list, &held);
    let sent = send(&mut draft, &read);
    confirm(&mut draft, &sent[0]);
    assert!(draft.changes(&read).is_empty());

    assert!(draft.show_lists(&list, CALENDAR));
    let lists = drawn(&draft, &read, CALENDAR).lists.unwrap();
    assert!(lists[0].options.iter().all(|option| option.picked));
    assert!(draft.changes(&read).is_empty(), "opening alone");
    // Work · 1 alone is what the older choices have picked, but not what
    // was granted since.
    assert!(draft.pick(&list, CALENDAR, older, "calendar", WORK_2));
    let changes = draft.changes(&read);
    assert_eq!(changes.len(), 1);
    assert_eq!(calendars(&changes[0]), Some(&[WORK_1.to_owned()][..]));
    assert!(draft.pick(&list, CALENDAR, older, "calendar", WORK_2));
    assert!(draft.changes(&read).is_empty(), "as granted again");
    assert!(draft.pick(&list, CALENDAR, older, "calendar", WORK_2));
    let sent = send(&mut draft, &read);
    confirm(&mut draft, &sent[0]);
    settled(
        &drawn(&draft, &read, CALENDAR),
        Check::On,
        Some("Reads: Work \u{b7} 1"),
    );
    assert!(draft.changes(&read).is_empty());
}

/// Unticking a confirmed ability, or ticking one back on that a confirmed
/// change turned off, is a change against what was confirmed: it is sent
/// once.
#[test]
fn changing_a_confirmed_ability_back_is_sent_once() {
    let list = list(false);
    let held = calendar_only("ungranted");
    let read = read(&list, &held);
    let mut draft = calendar_on(&list, &held);
    assert!(draft.toggle(&list, CALENDAR));
    assert!(drawn(&draft, &read, CALENDAR).changed);
    assert_eq!(draft.changes(&read)[0].kind, ChangeKind::Revoke);
    assert!(draft.toggle(&list, CALENDAR));
    assert!(draft.changes(&read).is_empty(), "on again, as granted");
    assert!(draft.toggle(&list, CALENDAR));
    let sent = send(&mut draft, &read);
    assert_eq!(sent.len(), 1);
    confirm(&mut draft, &sent[0]);
    settled(&drawn(&draft, &read, CALENDAR), Check::Off, None);
    assert!(draft.changes(&read).is_empty());

    // The same over a list and choices that have it on.
    let list = super::list(true);
    let held = calendar_only("granted");
    let read = super::read(&list, &held);
    let mut draft = Abilities::new();
    assert!(draft.toggle(&list, CALENDAR));
    let sent = send(&mut draft, &read);
    confirm(&mut draft, &sent[0]);
    settled(&drawn(&draft, &read, CALENDAR), Check::Off, None);
    assert_eq!(section(&read, &draft).count.as_deref(), Some("0 of 3 on"));
    assert!(draft.changes(&read).is_empty());
    assert!(draft.toggle(&list, CALENDAR));
    assert_eq!(draft.changes(&read).len(), 1);
    assert!(draft.pending(&read).checks, "a grant asks for the check");
}

/// A list or choices read before the answer never bring a finished grant
/// back, however late they land. The first of each read after it say how
/// the ability stands, each for its own part, even where something else
/// changed it since.
#[test]
fn only_reads_after_the_answer_replace_it() {
    let off = list(false);
    let older = calendar_only("ungranted");
    let mut draft = calendar_on(&off, &older);
    let work_1 = Some("Reads: Work \u{b7} 1");
    for number in [STARTED - 1, STARTED] {
        assert!(!draft.listed(number) && !draft.chosen(CALENDAR, number));
        settled(
            &drawn(&draft, &read(&off, &older), CALENDAR),
            Check::On,
            work_1,
        );
        assert!(draft.changes(&read(&off, &older)).is_empty(), "{number}");
    }

    // The later list alone: on, still with the picks that were granted.
    let mut agreed = draft.clone();
    let on = list(true);
    assert!(agreed.listed(STARTED + 1));
    settled(
        &drawn(&agreed, &read(&on, &older), CALENDAR),
        Check::On,
        work_1,
    );
    assert!(!agreed.chosen(CONTACTS, STARTED + 2), "another ability's");
    assert!(agreed.chosen(CALENDAR, STARTED + 2));
    let gone = calendar_only("gone");
    settled(
        &drawn(&agreed, &read(&on, &gone), CALENDAR),
        Check::On,
        Some("Reads nothing now."),
    );

    // The later list says off again: turned off somewhere else.
    assert!(draft.listed(STARTED + 1));
    let now = read(&off, &older);
    settled(&drawn(&draft, &now, CALENDAR), Check::Off, None);
    assert!(draft.changes(&now).is_empty(), "nothing by itself");
    assert!(draft.toggle(&off, CALENDAR));
    assert!(
        draft.changes(&now).is_empty(),
        "a turn-on starts with nothing picked, not with the last grant"
    );
    assert!(draft.pick(
        &off,
        CALENDAR,
        read_ref(&older, CALENDAR),
        "calendar",
        WORK_2
    ));
    let changes = draft.changes(&now);
    assert_eq!(calendars(&changes[0]), Some(&[WORK_2.to_owned()][..]));
}

/// A turn-off that answered that something already under way may still
/// finish confirms nothing: the ability stands as listed, not as an earlier
/// Save left it, and a later list that has it on is somebody's new grant. A
/// turn-on confirmed over a list that still says so ends that line.
#[test]
fn an_unconfirmed_turn_off_leaves_the_ability_as_listed() {
    let off = list(false);
    let held = calendar_only("ungranted");
    let mut draft = calendar_on(&off, &held);
    assert!(draft.toggle(&off, CALENDAR));
    let sent = send(&mut draft, &read(&off, &held));
    assert!(draft.finish_unconfirmed(&sent[0]).unwrap().done);
    settled(
        &drawn(&draft, &read(&off, &held), CALENDAR),
        Check::Off,
        None,
    );
    let on = list(true);
    let granted = calendar_only("granted");
    settled(
        &drawn(&draft, &read(&on, &granted), CALENDAR),
        Check::On,
        Some("Reads: Work \u{b7} 1"),
    );
    assert!(draft.changes(&read(&on, &granted)).is_empty());

    let mut open = list(false);
    open[0].withdrawing = true;
    let now = read(&open, &held);
    assert!(
        drawn(&Abilities::new(), &now, CALENDAR)
            .unconfirmed
            .is_some()
    );
    let again = drawn(&calendar_on(&open, &held), &now, CALENDAR);
    settled(&again, Check::On, Some("Reads: Work \u{b7} 1"));
    assert_eq!(again.unconfirmed, None);
}

/// Another version of a confirmed ability is a new row: it stands as its
/// list says, and nothing of the version before is held for it.
#[test]
fn a_replaced_ability_forgets_what_was_confirmed() {
    let list = list(false);
    let held = calendar_only("ungranted");
    let mut draft = calendar_on(&list, &held);
    let newer = replaced(&list, &[CALENDAR], "2.0.0");
    assert_eq!(draft.on(&newer[0]), Some(false));
    assert!(draft.changes(&read(&newer, &held)).is_empty());
    assert!(draft.holds_stale(&newer) && draft.forget_stale(&newer));
    assert_eq!(draft, Abilities::new());
}

/// A grant whose answer was lost is checked against what its abilities were
/// before it. The list the page holds may still have an ability off that an
/// earlier Save turned on: taken from that list, a lost change of its picks
/// would count as saved because the ability is on.
#[test]
fn a_lost_grants_check_goes_by_what_was_confirmed_before_it() {
    let list = pretag_list();
    let held = held();
    let read = under(&list, &held, GrantItems::Max(16));
    let mut draft = Abilities::new();
    turn_on_two(&mut draft, &list, &held);
    let sent = send(&mut draft, &read);
    let contacts = &sent[0];
    confirm(&mut draft, contacts);
    let mut after = list.clone();
    for row in &mut after {
        row.state = State::Granted;
    }
    let edit = std::slice::from_ref(contacts);
    let by_list = BatchBefore::new(edit, &list).unwrap();
    assert_eq!(by_list.checked(Some(&after)), Checked::Saved(vec![None]));
    let before = draft.batch_before(edit, &list).unwrap();
    assert_eq!(before.checked(Some(&after)), Checked::Unknown);
    // Reminders was off before this grant, so being on means it was saved.
    let reminders = std::slice::from_ref(&sent[1]);
    let before = draft.batch_before(reminders, &list).unwrap();
    assert_eq!(before.checked(Some(&after)), Checked::Saved(vec![None]));
}

/// One Save sends the page's configuration, a plugin's grant and an
/// ability's. The two grants are confirmed and the configuration is
/// refused, in any order. The foot says only why the configuration wasn't
/// saved, and the next press sends that alone, with every list still the
/// one from before.
#[test]
fn a_refused_configuration_never_sends_a_confirmed_grant_again() {
    const DRIVE: &str = "@cortexkit/plugin-drive";
    let installed = [Access {
        package: DRIVE.to_owned(),
        state: plugin_access::State::None,
        shared: false,
        title: None,
        record: None,
    }];
    let list = list(false);
    let held = calendar_only("ungranted");
    let read = read(&list, &held);
    let samples: Value =
        serde_json::from_str(fixture!("agent-configuration-v1.5/samples.json")).unwrap();
    let fresh = configuration(&serde_json::to_vec(&samples["fresh"]["reply"]).unwrap()).unwrap();
    for order in [
        [0, 1, 2],
        [0, 2, 1],
        [1, 0, 2],
        [1, 2, 0],
        [2, 0, 1],
        [2, 1, 0],
    ] {
        let mut page = Draft::new(fresh.clone());
        assert!(page.toggle(&Item::capability("shell.exec/v1"), false));
        let mut switches = plugins::Switches::new();
        assert!(switches.toggle(&installed, DRIVE));
        let mut draft = Abilities::new();
        assert!(draft.toggle(&list, CALENDAR));
        let choices = read_ref(&held, CALENDAR);
        assert!(draft.pick(&list, CALENDAR, choices, "calendar", WORK_1));

        // The configuration's request, and everything one press would send.
        let press = |page: &Draft, save: &Save, switches: &plugins::Switches, draft: &Abilities| {
            let (_, configure) = save
                .request_batch(AGENT, &page.batch().unwrap(), || "key".into())
                .unwrap();
            let servers = plugins::Servers::NONE;
            let operation = save_operation(
                AGENT,
                Some(&configure),
                &switches.changes(Some(&installed), servers),
                &draft.calls(&read).unwrap(),
                GrantItems::Absent,
            )
            .unwrap();
            (configure, operation)
        };
        let mut save = Save::default();
        let (configure, operation) = press(&page, &save, &switches, &draft);
        let sent: Vec<Value> = serde_json::from_str(&operation.choice).unwrap();
        let methods: Vec<&Value> = sent.iter().map(|call| &call["method"]).collect();
        assert_eq!(
            methods,
            [
                "agent.configure",
                "plugin_access.grant",
                "ability_access.grant"
            ]
        );
        save.start_batch(page.batch().unwrap(), configure.clone());
        let switch = switches.changes(Some(&installed), plugins::Servers::NONE);
        switches.start(&switch);
        let change = send(&mut draft, &read);
        for answer in order {
            match answer {
                0 => {
                    let refused = Err(Refused::Changed(Some(8)));
                    assert!(save.finish_batch(&mut page, &configure, refused).is_some());
                }
                1 => {
                    let state = Ok(plugin_access::State::Granted);
                    let switched = switches.finish_after(&switch[0], state, STARTED);
                    assert_eq!(switched, Some(true));
                }
                _ => confirm(&mut draft, &change[0]),
            }
        }

        let shown = foot(
            Mode::Alfonso,
            &page,
            &save,
            switches.pending(Some(&installed)),
            &draft.pending(&read),
        );
        let words = crate::panes::persona_config::refusal_words(&Refused::Changed(Some(8)));
        assert_eq!(shown.note, Some((words, true)), "{order:?}");
        assert_eq!(shown.label, "Save", "no check is left to pass");
        assert!(shown.can_save);
        let (_, next) = press(&page, &save, &switches, &draft);
        assert_eq!(next, configure.operation(), "that alone, {order:?}");
        // With the configuration's change undone, nothing is left to save.
        assert!(page.toggle(&Item::capability("shell.exec/v1"), false));
        let left = foot(
            Mode::Alfonso,
            &page,
            &save,
            switches.pending(Some(&installed)),
            &draft.pending(&read),
        );
        assert_eq!((left.note, left.can_save), (None, false), "{order:?}");
    }
}
