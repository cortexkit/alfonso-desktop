//! A helper on the ability's computer that reads one kind of data for
//! abilities, and couldn't be verified or is at another version than
//! Browser and Computer Use there. The refusals here are made up in the
//! shape Browser and Computer Use gives them, since its recorded samples
//! in `fixtures/ability-access-v8` have none.

use super::*;
use crate::wire::Op;

const HERE: &str = "Update Browser and Computer Use on this computer.";
const THERE: &str = "Update Browser and Computer Use there.";

/// A store refusal for `reason` naming the reader `token`, or none.
fn body(reason: &str, token: Option<&str>) -> Vec<u8> {
    let mut detail = serde_json::json!({ "reason": reason });
    if let Some(token) = token {
        detail["token"] = token.into();
    }
    let body = serde_json::json!({ "outcome": "ability_store_unavailable", "detail": detail });
    serde_json::to_vec(&body).unwrap()
}

/// The same as a choices read decodes it.
fn refused(reason: &str, token: Option<&str>) -> Refusal {
    chosen(&body(reason, token)).unwrap_err()
}

fn unverified(token: &str) -> Refusal {
    refused("helper_unverified", Some(token))
}

fn mismatch(token: &str) -> Refusal {
    refused("helper_revision_mismatch", Some(token))
}

/// The words for an unverified reader of `feature` on `at`, then `update`.
fn verify(feature: &str, at: &str, update: &str) -> String {
    format!("Alfonso couldn\u{2019}t verify the {feature} reader on {at}. {update}")
}

/// The words for a reader of `feature` at another version on `at`.
fn versions(feature: &str, at: &str, update: &str) -> String {
    format!(
        "The {feature} reader and Browser and Computer Use are different versions on {at}. \
         {update}"
    )
}

/// Calendar's choices refused with `refusal`.
fn calendar_refused(refusal: Refusal) -> BTreeMap<String, ChoicesRead> {
    BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Refused(refusal))])
}

/// What `id`'s row says was refused, over `read` with `draft`.
fn said(read: &Read<'_>, draft: &Abilities, id: &str) -> Option<String> {
    row_of(&section(read, draft), id).refused.clone()
}

/// An ability installed at 1.0.0 in `state`.
fn ability(id: &str, title: &str, state: State) -> Ability {
    Ability {
        ability: id.into(),
        title: title.into(),
        state,
        unavailable: None,
        version: "1.0.0".into(),
        acts: false,
        changes: None,
        withdrawing: false,
        message: None,
    }
}

/// A saved grant whose choices a reader refused says so under its row,
/// here and on a paired computer, naming the computer the ability is on
/// by its saved name or as this or another computer when it has none.
/// Only where the ability is here does it say to update this computer, even
/// when a paired computer has this one's name. The list says it is on, so
/// the row says it stays on; it shows nothing it reads and sends nothing.
#[test]
fn a_saved_grants_reader_refusal_names_its_computer_and_says_it_stays_on() {
    let on = list(true);
    type Words = fn(&str, &str, &str) -> String;
    for (refusal, words) in [
        (unverified("cap/calendar.read@1"), verify as Words),
        (mismatch("cap/calendar.read@1"), versions),
    ] {
        let held = calendar_refused(refusal.clone());
        let draft = Abilities::new();
        let stays = |at: &str, update: &str| {
            Some(format!(
                "Calendar stays on. {}",
                words("Calendar", at, update)
            ))
        };
        let shown = section(&read(&on, &held), &draft);
        let calendar = row_of(&shown, CALENDAR);
        assert_eq!(calendar.refused, stays("mac-garden", HERE), "{refusal:?}");
        assert_eq!(calendar.check, Check::On);
        assert_eq!((&calendar.reads, &calendar.lists), (&None, &None));
        assert_eq!(draft.pending(&read(&on, &held)), AbilitySave::default());
        let unnamed = Read {
            computer: None,
            ..read(&on, &held)
        };
        assert_eq!(
            said(&unnamed, &draft, CALENDAR),
            stays("this computer", HERE)
        );
        for (name, at) in [
            (Some("Workshop"), "Workshop"),
            (None, "another computer"),
            (Some("  "), "another computer"),
            // Named as this computer is, it is still the paired one.
            (Some("mac-garden"), "mac-garden"),
        ] {
            let there = paired(&on, &held, name, true);
            assert_eq!(said(&there, &draft, CALENDAR), stays(at, THERE), "{name:?}");
            assert!(draft.changes(&there).is_empty());
        }
        // Turned off in the draft, the row is about the turn-off alone.
        let mut off = Abilities::new();
        assert!(off.toggle(&on, CALENDAR));
        assert_eq!(said(&read(&on, &held), &off, CALENDAR), None);
    }
}

/// A row ticked on whose choices a reader refused says so, and the list
/// says it is off, so it stays off; nothing is picked or sent.
#[test]
fn a_ticked_rows_reader_refusal_says_it_stays_off() {
    let off = list(false);
    let held = calendar_refused(mismatch("cap/calendar.read@1"));
    let mut draft = Abilities::new();
    assert!(draft.toggle(&off, CALENDAR));
    let here = read(&off, &held);
    let calendar = section(&here, &draft);
    let calendar = row_of(&calendar, CALENDAR);
    assert_eq!(
        calendar.refused,
        Some(format!(
            "Calendar stays off. {}",
            versions("Calendar", "mac-garden", HERE)
        ))
    );
    assert_eq!((&calendar.lists, &calendar.note), (&None, &None));
    assert!(draft.changes(&here).is_empty());
    assert_eq!(draft.pending(&here).waiting, None);
    let there = paired(&off, &held, Some("Workshop"), true);
    assert_eq!(
        said(&there, &draft, CALENDAR),
        Some(format!(
            "Calendar stays off. {}",
            versions("Calendar", "Workshop", THERE)
        ))
    );
    // An off row the person didn't tick says nothing of a refusal held for
    // it.
    let held = calendar_refused(unverified("cap/calendar.read@1"));
    assert_eq!(said(&read(&off, &held), &Abilities::new(), CALENDAR), None);
}

/// A grant refused by the reader keeps the person's change on the row. The
/// words say the ability stays as the list has it: off for a turn-on, and
/// on for picks changed on an ability already on, which was never off.
#[test]
fn a_refused_grant_says_it_stays_as_the_list_has_it() {
    let off = list(false);
    let ungranted = choices("ungranted");
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(ungranted.clone()))]);
    for place in [
        Place::Here,
        Place::Paired {
            name: Some("Workshop"),
            switchable: true,
        },
    ] {
        let shown = Read {
            place,
            ..read(&off, &held)
        };
        let mut draft = Abilities::new();
        assert!(draft.toggle(&off, CALENDAR));
        assert!(draft.pick(&off, CALENDAR, &ungranted, "calendar", WORK_1));
        let changes = draft.changes(&shown);
        draft.start(&changes);
        let result = wire::switched(
            Op::AbilityAccessGrant,
            &body("helper_unverified", Some("cap/calendar.read@1")),
        );
        assert_eq!(
            draft.finish_after(&changes[0], result, 0),
            Some(Finished {
                done: false,
                read_choices: false,
            })
        );
        let (at, update) = match place {
            Place::Here => ("mac-garden", HERE),
            _ => ("Workshop", THERE),
        };
        let calendar = section(&shown, &draft);
        let calendar = row_of(&calendar, CALENDAR);
        assert_eq!(
            calendar.refused,
            Some(format!(
                "Calendar stays off. {}",
                verify("Calendar", at, update)
            ))
        );
        assert_eq!(calendar.check, Check::On, "the person's tick stays");
    }

    let on = list(true);
    let granted = choices("granted");
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(granted.clone()))]);
    let mut draft = Abilities::new();
    assert!(draft.show_lists(&on, CALENDAR));
    assert!(draft.pick(&on, CALENDAR, &granted, "calendar", WORK_2));
    let changes = draft.changes(&read(&on, &held));
    assert!(changes[0].on(), "a grant");
    draft.start(&changes);
    let result = wire::switch_reply(
        Op::AbilityAccessGrant,
        Ok(body(
            "helper_revision_mismatch",
            Some("cap/calendar.read@1"),
        )),
    );
    draft.finish_after(&changes[0], result, 0);
    assert_eq!(
        said(&read(&on, &held), &draft, CALENDAR),
        Some(format!(
            "Calendar stays on. {}",
            versions("Calendar", "mac-garden", HERE)
        ))
    );
}

/// Where the list can't confirm the ability's state, the reader is still
/// named but the row says nothing of whether it stays on: after a failed
/// read of the list, over a paired list that a check may not change,
/// while a call for it is on its way, or for a state this app doesn't
/// know.
#[test]
fn without_a_confirmed_state_a_reader_refusal_claims_none() {
    let on = list(true);
    let held = calendar_refused(unverified("cap/calendar.read@1"));
    let draft = Abilities::new();
    let failed = Read {
        failed: Some("Browser and Computer Use can\u{2019}t be reached right now."),
        ..read(&on, &held)
    };
    assert_eq!(
        said(&failed, &draft, CALENDAR),
        Some(verify("Calendar", "mac-garden", HERE))
    );
    let held_back = paired(&on, &held, Some("Workshop"), false);
    assert_eq!(
        said(&held_back, &draft, CALENDAR),
        Some(verify("Calendar", "Workshop", THERE))
    );

    // A grant on its way when its choices are read again and refused.
    let off = list(false);
    let ungranted = choices("ungranted");
    let before = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(ungranted.clone()))]);
    let mut draft = Abilities::new();
    assert!(draft.toggle(&off, CALENDAR));
    assert!(draft.pick(&off, CALENDAR, &ungranted, "calendar", WORK_1));
    let changes = draft.changes(&read(&off, &before));
    draft.start(&changes);
    let after = calendar_refused(mismatch("cap/calendar.read@1"));
    assert_eq!(
        said(&read(&off, &after), &draft, CALENDAR),
        Some(versions("Calendar", "mac-garden", HERE))
    );

    // The list stops giving a state this app knows after the refusal.
    draft.finish_after(&changes[0], Err(unverified("cap/calendar.read@1")), 0);
    let mut unknown = off.clone();
    unknown[0].state = State::Other;
    assert_eq!(
        said(&read(&unknown, &before), &draft, CALENDAR),
        Some(verify("Calendar", "mac-garden", HERE))
    );
    assert_eq!(
        said(&read(&off, &before), &draft, CALENDAR),
        Some(format!(
            "Calendar stays off. {}",
            verify("Calendar", "mac-garden", HERE)
        )),
        "the list confirms it again"
    );
}

/// A reader is named by the kind of data it reads, never by its token;
/// with no token this app knows, by the ability's title. The row says the
/// ability stays on only when the reader is that first-party ability's
/// own: not for another kind of data, an unknown token, or another
/// publisher's ability of the same title.
#[test]
fn only_the_abilitys_own_reader_says_whether_it_stays_on() {
    let on = list(true);
    let draft = Abilities::new();
    for (refusal, words) in [
        (
            unverified("cap/contacts.read@1"),
            verify("Contacts", "mac-garden", HERE),
        ),
        (
            mismatch("cap/mail.read@1"),
            versions("Mail", "mac-garden", HERE),
        ),
        (
            unverified("cap/notes.read@1"),
            verify("Calendar", "mac-garden", HERE),
        ),
        (
            refused("helper_revision_mismatch", None),
            versions("Calendar", "mac-garden", HERE),
        ),
    ] {
        let held = calendar_refused(refusal.clone());
        let shown = said(&read(&on, &held), &draft, CALENDAR);
        assert_eq!(shown.as_deref(), Some(words.as_str()), "{refusal:?}");
    }

    let acme = [ability(
        "@acme/ability-calendar",
        "Calendar",
        State::Granted,
    )];
    let held = BTreeMap::from([(
        "@acme/ability-calendar".to_owned(),
        ChoicesRead::Refused(unverified("cap/calendar.read@1")),
    )]);
    assert_eq!(
        said(&read(&acme, &held), &draft, "@acme/ability-calendar"),
        Some(verify("Calendar", "mac-garden", HERE))
    );

    let mail = "@cortexkit/ability-mail";
    let messages = "@cortexkit/ability-messages";
    let listed = [
        ability(mail, "Mail", State::Granted),
        ability(messages, "Messages", State::None),
    ];
    let held = BTreeMap::from([
        (
            mail.to_owned(),
            ChoicesRead::Refused(unverified("cap/mail.read@1")),
        ),
        (
            messages.to_owned(),
            ChoicesRead::Refused(mismatch("cap/messages.read@1")),
        ),
    ]);
    let mut draft = Abilities::new();
    assert!(draft.toggle(&listed, messages));
    let there = paired(&listed, &held, Some("Workshop"), true);
    assert_eq!(
        said(&there, &draft, mail),
        Some(format!(
            "Mail stays on. {}",
            verify("Mail", "Workshop", THERE)
        ))
    );
    assert_eq!(
        said(&there, &draft, messages),
        Some(format!(
            "Messages stays off. {}",
            versions("Messages", "Workshop", THERE)
        ))
    );
}

/// A store refusal for a reason this app doesn't know says only that it
/// was refused: not that the data is missing, nor that access needs
/// setting up. The two it knows keep their words.
#[test]
fn a_store_refusal_for_another_reason_says_only_it_was_refused() {
    let off = list(false);
    let mut draft = Abilities::new();
    assert!(draft.toggle(&off, CALENDAR));
    for (refusal, words) in [
        (
            refused("future_reason", Some("cap/calendar.read@1")),
            "Calendar stays off: Browser and Computer Use refused.",
        ),
        (
            chosen(br#"{"outcome":"ability_store_unavailable"}"#).unwrap_err(),
            "Calendar stays off: Browser and Computer Use refused.",
        ),
        (
            refused("source_missing", Some("cap/calendar.read@1")),
            "Calendar stays off: there\u{2019}s no calendar on this computer yet.",
        ),
        (
            refused("source_missing", Some("cap/notes.read@1")),
            "Calendar stays off: what it reads isn\u{2019}t on mac-garden.",
        ),
        (
            refused("setup_needed", Some("cap/calendar.read@1")),
            "Calendar needs access on mac-garden first. Allow it there, then try again.",
        ),
    ] {
        let held = calendar_refused(refusal);
        assert_eq!(
            said(&read(&off, &held), &draft, CALENDAR).as_deref(),
            Some(words)
        );
    }
    // Under a saved grant, a refusal other than a reader's still says
    // nothing here.
    let held = calendar_refused(refused("future_reason", None));
    assert_eq!(
        said(&read(&list(true), &held), &Abilities::new(), CALENDAR),
        None
    );
}

/// Where there is nothing to read, the row says what is missing by the kind of
/// data the refusal names, and on a paired computer by that computer's name.
#[test]
fn what_isnt_there_to_read_is_said_by_its_kind() {
    let off = list(false);
    let mut draft = Abilities::new();
    assert!(draft.toggle(&off, CALENDAR));
    for (token, missing) in [
        ("cap/calendar.read@1", "there\u{2019}s no calendar"),
        ("cap/contacts.read@1", "there are no contacts"),
        ("cap/reminders.read@1", "there are no reminders"),
        ("cap/mail.read@1", "no mail account is set up"),
        ("cap/messages.read@1", "there are no messages"),
    ] {
        let held = calendar_refused(refused("source_missing", Some(token)));
        assert_eq!(
            said(&read(&off, &held), &draft, CALENDAR),
            Some(format!(
                "Calendar stays off: {missing} on this computer yet."
            ))
        );
        let there = paired(&off, &held, Some("Workshop"), true);
        assert_eq!(
            said(&there, &draft, CALENDAR),
            Some(format!("Calendar stays off: {missing} on Workshop yet."))
        );
    }
}

/// A switch that was just turned on goes back to off when its ability's
/// choices can't be read: nothing is staged, and the row goes on saying why
/// until the switch is pressed again.
#[test]
fn a_switch_turned_on_goes_back_when_its_choices_cant_be_read() {
    let off = list(false);
    for (answer, words) in [
        (
            ChoicesRead::Refused(refused("future_reason", None)),
            "Calendar stays off: Browser and Computer Use refused.",
        ),
        (
            ChoicesRead::Outdated,
            "Calendar changed on this computer. Reopen this page to check what it can access.",
        ),
    ] {
        let mut draft = Abilities::new();
        assert!(draft.toggle(&off, CALENDAR));
        let reading = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Reading)]);
        assert!(!draft.turns_back(&off, &reading) && !draft.turn_back(&off, &reading));
        assert_eq!(draft.on(&off[0]), Some(true), "while they are read");

        let held = BTreeMap::from([(CALENDAR.to_owned(), answer)]);
        assert!(draft.turns_back(&off, &held) && draft.turn_back(&off, &held));
        assert!(!draft.turns_back(&off, &held), "once");
        let shown = section(&read(&off, &held), &draft);
        let calendar = row_of(&shown, CALENDAR);
        assert_eq!((calendar.check, calendar.changed), (Check::Off, false));
        assert_eq!(calendar.refused.as_deref(), Some(words));
        assert!(!draft.holds(), "nothing waits for Save");
        assert_eq!(draft.pending(&read(&off, &held)), AbilitySave::default());
        // What is read for another page leaves the words as they are.
        assert_eq!(
            said(&read(&off, &reading), &draft, CALENDAR).as_deref(),
            Some(words)
        );

        assert!(draft.toggle(&off, CALENDAR));
        let shown = section(&read(&off, &reading), &draft);
        let calendar = row_of(&shown, CALENDAR);
        assert_eq!(calendar.check, Check::On);
        assert_eq!(calendar.refused, None, "it is asked again");
    }
}

#[test]
fn a_reader_recheck_clears_the_setup_notice_without_enabling_the_ability() {
    for reader in [Reader::Mail, Reader::Messages] {
        let id = reader.ability();
        let mut off = list(false);
        off[0].ability = id.to_owned();
        off[0].title = reader.name().to_owned();
        let mut draft = Abilities::new();
        let held = BTreeMap::from([(id.to_owned(), ChoicesRead::Refused(Refusal::SetupNeeded))]);
        assert!(!draft.reader_setup(&off[0], held.get(id)));
        assert!(draft.toggle(&off, id));
        assert!(draft.turn_back(&off, &held));
        assert!(draft.reader_setup(&off[0], held.get(id)));
        assert!(
            said(&read(&off, &held), &draft, id)
                .unwrap()
                .contains("Full Disk Access")
        );
        let ready = BTreeMap::from([(id.to_owned(), ChoicesRead::Read(choices("ungranted")))]);
        assert!(!draft.reader_setup(&off[0], ready.get(id)));
        assert_eq!(said(&read(&off, &ready), &draft, id), None);
        assert_eq!(draft.on(&off[0]), Some(false));
        assert!(!draft.holds());
        assert_eq!(draft.pending(&read(&off, &ready)), AbilitySave::default());
    }
}

/// An ability that is on keeps its switch while its choices can't be read,
/// also when the person wants to change what it may do.
#[test]
fn an_ability_that_is_on_keeps_its_switch_when_its_choices_cant_be_read() {
    let on = list(true);
    let held = calendar_refused(refused("future_reason", None));
    let mut draft = Abilities::new();
    assert!(draft.show_lists(&on, CALENDAR));
    assert!(!draft.turns_back(&on, &held) && !draft.turn_back(&on, &held));
    assert_eq!(draft.on(&on[0]), Some(true));
}
