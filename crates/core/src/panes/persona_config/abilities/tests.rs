use std::collections::BTreeMap;

use serde_json::Value;

use super::*;
use crate::wire::ability_access::{chosen, listed};

mod address;
mod batch;
mod changes;
mod confirmed;
mod messages;
mod readers;
mod unconfirmed;

/// Calendar's row after the person cancelled verifying it's them.
const CALENDAR_DECLINED: &str =
    "Calendar stays off. Verifying it\u{2019}s you didn\u{2019}t complete.";

const AGENT: &str = "settings-agent";
const CALENDAR: &str = "@cortexkit/ability-calendar";
const CONTACTS: &str = "@cortexkit/ability-contacts";
const REMINDERS: &str = "@cortexkit/ability-reminders";
/// The rows of the pinned list of abilities that can't run, by reason.
const CHANGED: &str = "@acme/ability-sample-changed";
const REVOKED: &str = "@acme/ability-sample-revoked";
const UNENFORCEABLE: &str = "@acme/ability-sample-unenforceable";
const UNLISTED: &str = "@acme/ability-sample-unlisted";
const HOST: &str = "@acme/ability-sample-host";
const WORK_1: &str = "s77c223629b2459a5a2808aca";
const WORK_2: &str = "sb043ebca3238b859f51038f4";

fn list(granted: bool) -> Vec<Ability> {
    listed(if granted {
        fixture_bytes!("ability-access-v8/management/list.granted.reply.json")
    } else {
        fixture_bytes!("ability-access-v8/management/list.none.reply.json")
    })
    .unwrap()
}

fn choices(name: &str) -> Choices {
    chosen(match name {
        "ungranted" => fixture_bytes!("ability-access-v8/management/choices.ungranted.reply.json"),
        "granted" => fixture_bytes!("ability-access-v8/management/choices.granted.reply.json"),
        "gone" => {
            fixture_bytes!("ability-access-v8/management/choices.calendar-disappeared.reply.json")
        }
        other => panic!("no choices sample {other}"),
    })
    .unwrap()
}

/// A request's body as the sample beside it records it, without the final
/// newline the file adds.
fn recorded(text: &str) -> Vec<u8> {
    text.trim_end().as_bytes().to_vec()
}

/// No revoke answered that an ability isn't confirmed off yet.
static NONE_OPEN: Unconfirmed = Unconfirmed::new();

fn read<'a>(list: &'a [Ability], held: &'a BTreeMap<String, ChoicesRead>) -> Read<'a> {
    Read {
        list: Some(list),
        grant_items: GrantItems::Absent,
        failed: None,
        place: Place::Here,
        choices: held,
        unconfirmed: &NONE_OPEN,
        computer: Some("mac-garden"),
        name: "Clio",
        fonsos: &(),
    }
}

fn rows(section: &Section) -> &[AbilityRow] {
    match &section.body {
        Body::Rows(rows) => rows,
        other => panic!("no rows: {other:?}"),
    }
}

fn one(id: &str) -> Selections {
    Selections::from([("calendar".to_owned(), vec![id.to_owned()])])
}

#[test]
fn the_section_shows_each_ability_its_line_and_what_an_on_one_reads() {
    let list = list(true);
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices("granted")))]);
    let draft = Abilities::default();
    let shown = section(&read(&list, &held), &draft);
    assert_eq!(shown.count.as_deref(), Some("1 of 3 on"));
    assert_eq!(
        shown.about,
        "Choose what Clio may read here. Turning an ability on requires confirmation on this \
         computer."
    );
    let rows = rows(&shown);
    let titles: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
    assert_eq!(titles, ["Calendar", "Contacts", "Reminders"]);
    let calendar = &rows[0];
    assert_eq!(
        calendar.line,
        "@cortexkit \u{b7} version 1.0.0 \u{b7} It can read."
    );
    assert_eq!(calendar.check, Check::On);
    assert_eq!(calendar.reads.as_deref(), Some("Reads: Work \u{b7} 1"));
    assert!(calendar.opens && calendar.lists.is_none() && !calendar.changed);
    // An off row's line comes from the list alone: opening the page reads
    // no off ability's choices, which could ask this computer's person.
    assert_eq!(
        rows[1].line,
        "@cortexkit \u{b7} version 1.0.0 \u{b7} It can read."
    );
    assert_eq!(rows[1].check, Check::Off);
    assert_eq!(rows[1].reads, None);
    let pending = draft.pending(&read(&list, &held));
    assert_eq!(pending, AbilitySave::default());
}

#[test]
fn ticking_reads_its_choices_and_a_pick_makes_a_grant_that_echoes_them() {
    let list = list(false);
    let mut draft = Abilities::default();
    assert!(draft.toggle(&list, CALENDAR));
    let reading = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Reading)]);
    let calendar = rows(&section(&read(&list, &reading), &draft))[0].clone();
    assert_eq!(calendar.check, Check::On);
    assert_eq!(
        calendar.note.as_deref(),
        Some("Reading what Calendar may reach\u{2026}")
    );
    let waits = draft.pending(&read(&list, &reading));
    assert_eq!(waits.waiting.as_deref(), calendar.note.as_deref());
    assert_eq!(waits.changes, 0);

    let choices = choices("ungranted");
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices.clone()))]);
    let calendar = rows(&section(&read(&list, &held), &draft))[0].clone();
    let lists = calendar.lists.as_ref().expect("its lists open under it");
    assert_eq!(lists[0].label, "Calendars it may read");
    assert_eq!(lists[0].hint, "Choose up to 2");
    assert!(
        lists[0].options.iter().all(|option| !option.picked),
        "nothing is picked but what the choices say"
    );
    assert_eq!(calendar.note, None);
    // Every list may be left empty here, but a grant needs one pick; the
    // line names what the list lists.
    assert_eq!(
        draft.pending(&read(&list, &held)).waiting.as_deref(),
        Some("Choose at least one calendar first.")
    );

    assert!(draft.pick(&list, CALENDAR, &choices, "calendar", WORK_1));
    let pending = draft.pending(&read(&list, &held));
    assert_eq!(
        pending,
        AbilitySave {
            changes: 1,
            sending: false,
            waiting: None,
            checks: true,
            blocked: None,
        }
    );
    assert_eq!(
        save_label(&pending),
        computer_check::verify_to(super::super::SAVE)
    );
    let changes = draft.changes(&read(&list, &held));
    assert_eq!(
        changes,
        [Change {
            ability: CALENDAR.into(),
            kind: ChangeKind::Grant {
                picks: one(WORK_1),
                reach_digest: choices.reach_digest.clone(),
                changes: None,
            },
        }]
    );
    assert_eq!(
        changes[0].request(AGENT).body(),
        recorded(fixture!("ability-access-v8/management/grant.request.json"))
    );
}

#[test]
fn unticking_an_on_ability_revokes_it_with_no_check() {
    let list = list(true);
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices("granted")))]);
    let mut draft = Abilities::default();
    assert!(draft.toggle(&list, CALENDAR));
    let pending = draft.pending(&read(&list, &held));
    assert_eq!((pending.changes, pending.checks), (1, false));
    assert_eq!(save_label(&pending), "Save");
    let changes = draft.changes(&read(&list, &held));
    assert_eq!(
        changes[0].request(AGENT).body(),
        recorded(fixture!("ability-access-v8/management/revoke.request.json"))
    );
    let calendar = rows(&section(&read(&list, &held), &draft))[0].clone();
    assert_eq!(
        calendar.reads, None,
        "an unticked row says nothing it reads"
    );
    assert!(draft.toggle(&list, CALENDAR), "ticked back: no change");
    assert!(draft.changes(&read(&list, &held)).is_empty());
}

#[test]
fn the_reads_line_opens_the_lists_and_a_changed_pick_is_a_grant() {
    let list = list(true);
    let choices = choices("granted");
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices.clone()))]);
    let mut draft = Abilities::default();
    assert!(draft.open(&list, CALENDAR));
    let calendar = rows(&section(&read(&list, &held), &draft))[0].clone();
    let ticks: Vec<bool> = calendar.lists.as_ref().unwrap()[0]
        .options
        .iter()
        .map(|option| option.picked)
        .collect();
    assert_eq!(ticks, [true, false], "pre-ticked from what it reaches");
    assert!(
        draft.changes(&read(&list, &held)).is_empty(),
        "opening alone"
    );
    assert!(draft.pick(&list, CALENDAR, &choices, "calendar", WORK_2));
    let changes = draft.changes(&read(&list, &held));
    let [
        Change {
            kind: ChangeKind::Grant { picks, .. },
            ..
        },
    ] = changes.as_slice()
    else {
        panic!("one grant: {changes:?}");
    };
    assert_eq!(
        picks,
        &Selections::from([(
            "calendar".to_owned(),
            vec![WORK_1.to_owned(), WORK_2.to_owned()]
        )])
    );
    assert!(draft.pending(&read(&list, &held)).checks);
    // Opening it again folds it, with no change.
    assert!(draft.open(&list, CALENDAR));
    assert!(draft.changes(&read(&list, &held)).is_empty());
    assert!(
        rows(&section(&read(&list, &held), &draft))[0]
            .lists
            .is_none()
    );
}

/// The calendar choices with a list that picks Work · 1 at first, can be
/// searched and names a line under each calendar: the members Messages'
/// and Mail's newer choices carry.
fn with_newer_members(mut choices: Choices) -> Choices {
    let list = &mut choices.sections[0];
    list.default = vec![WORK_1.to_owned()];
    list.searchable = true;
    list.empty = Some("No calendars yet.".into());
    for option in &mut list.options {
        option.detail = Some(format!("{} on mac-garden", option.label));
    }
    choices
}

/// Only an ability that is off and whose choices name no picks starts from
/// what its lists pick at first. One that is on never does, even with its
/// picks left out of its choices: they may only be out of date.
#[test]
fn only_a_fresh_grant_starts_from_what_its_lists_pick_at_first() {
    let off = list(false);
    let fresh = with_newer_members(choices("ungranted"));
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(fresh.clone()))]);
    let mut draft = Abilities::default();
    assert!(draft.toggle(&off, CALENDAR));
    let calendar = rows(&section(&read(&off, &held), &draft))[0].clone();
    let lists = calendar.lists.expect("its lists open under it");
    let ticks: Vec<bool> = lists[0]
        .options
        .iter()
        .map(|option| option.picked)
        .collect();
    assert_eq!(ticks, [true, false], "Work · 1 is picked at first");
    assert_eq!(
        lists[0].options[0].detail.as_deref(),
        Some("Work \u{b7} 1 on mac-garden")
    );
    assert_eq!(
        lists[0].search,
        Some(Searchable {
            empty: Some("No calendars yet.".into())
        })
    );
    assert_eq!(
        draft.changes(&read(&off, &held)),
        [Change {
            ability: CALENDAR.into(),
            kind: ChangeKind::Grant {
                picks: one(WORK_1),
                reach_digest: fresh.reach_digest.clone(),
                changes: None,
            },
        }],
        "a grant of what is picked at first waits for Save alone"
    );
    // Picking from there starts from what was picked at first.
    assert!(draft.pick(&off, CALENDAR, &fresh, "calendar", WORK_2));
    let changes = draft.changes(&read(&off, &held));
    let [
        Change {
            kind: ChangeKind::Grant { picks, .. },
            ..
        },
    ] = changes.as_slice()
    else {
        panic!("one grant: {changes:?}");
    };
    assert_eq!(
        picks,
        &Selections::from([(
            "calendar".to_owned(),
            vec![WORK_1.to_owned(), WORK_2.to_owned()]
        )])
    );

    let on = list(true);
    let mut stale = with_newer_members(choices("granted"));
    stale.picks = None;
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(stale))]);
    let mut draft = Abilities::default();
    assert!(draft.open(&on, CALENDAR));
    let calendar = rows(&section(&read(&on, &held), &draft))[0].clone();
    assert!(
        calendar.lists.unwrap()[0]
            .options
            .iter()
            .all(|option| !option.picked),
        "an ability that is on picks nothing at first"
    );
}

#[test]
fn a_default_only_fills_a_missing_section_of_an_off_ability() {
    let rows = list(false);
    let mut reply: Value = serde_json::from_slice(fixture_bytes!(
        "ability-access-v8/management/choices.ungranted.reply.json"
    ))
    .unwrap();
    let first = &mut reply["result"]["sections"][0];
    first["default"] = serde_json::json!([WORK_1]);
    first["exclusive"] = serde_json::json!([WORK_1]);
    first["searchable"] = Value::Bool(true);
    first["empty"] = Value::String("No calendars yet.".into());
    first["options"][1]["detail"] = Value::String("Work account".into());
    let mut second = first.clone();
    second["key"] = Value::String("other".into());
    reply["result"]["sections"]
        .as_array_mut()
        .unwrap()
        .push(second);
    reply["result"]["picks"] = serde_json::json!({"other": []});
    let choices = chosen(&serde_json::to_vec(&reply).unwrap()).unwrap();
    let mut draft = Abilities::default();
    assert!(draft.toggle(&rows, CALENDAR));
    let projected = lists(&choices.sections, &draft.picked(&rows[0], &choices), true);
    assert!(projected[0].options[0].picked);
    assert!(projected[0].options[0].alone);
    assert_eq!(
        projected[0].options[1].detail.as_deref(),
        Some("Work account")
    );
    assert_eq!(
        projected[0].search.as_ref().unwrap().empty.as_deref(),
        Some("No calendars yet.")
    );
    assert!(!projected[1].options[0].picked);
    assert!(draft.pick(&rows, CALENDAR, &choices, "calendar", WORK_2));
    assert!(draft.pick(&rows, CALENDAR, &choices, "other", WORK_1));
    let picks = draft.picked(&rows[0], &choices);
    assert_eq!(picks["calendar"], [WORK_2]);
    assert_eq!(picks["other"], [WORK_1]);
    assert!(draft.pick(&rows, CALENDAR, &choices, "calendar", WORK_1));
    assert_eq!(draft.picked(&rows[0], &choices)["calendar"], [WORK_1]);
    assert!(draft.pick(&rows, CALENDAR, &choices, "calendar", WORK_1));
    assert!(!draft.picked(&rows[0], &choices).contains_key("calendar"));
}

#[test]
fn changed_choices_cannot_send_a_newly_exclusive_pair() {
    let rows = list(false);
    let mut offer = choices("ungranted");
    let mut draft = Abilities::default();
    assert!(draft.toggle(&rows, CALENDAR));
    assert!(draft.pick(&rows, CALENDAR, &offer, "calendar", WORK_1));
    assert!(draft.pick(&rows, CALENDAR, &offer, "calendar", WORK_2));
    assert!(matches!(
        draft.change(&rows[0], Some(&ChoicesRead::Read(offer.clone()))),
        Some(Ok(_))
    ));
    offer.sections[0].exclusive = vec![WORK_1.to_owned()];
    assert!(matches!(
        draft.change(&rows[0], Some(&ChoicesRead::Read(offer))),
        Some(Err(_))
    ));
}

#[test]
fn an_on_ability_whose_reach_is_gone_reads_nothing() {
    let list = list(true);
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices("gone")))]);
    let calendar = rows(&section(&read(&list, &held), &Abilities::default()))[0].clone();
    assert_eq!(calendar.reads.as_deref(), Some("Reads nothing now."));
}

/// Each sample refusal of a grant stays on the row in red, in its words.
#[test]
fn each_refusal_stays_on_its_row_in_its_own_words() {
    let list = list(false);
    let choices = choices("ungranted");
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices.clone()))]);
    let reply = |name: &str| -> &'static [u8] {
        match name {
            "operator_confirmation_declined" => fixture_bytes!(
                "ability-access-v8/management/operator_confirmation_declined.reply.json"
            ),
            "presence_unavailable" => {
                fixture_bytes!("ability-access-v8/management/presence_unavailable.reply.json")
            }
            "ability_changed" => {
                fixture_bytes!("ability-access-v8/management/ability_changed.reply.json")
            }
            "setup_needed" => fixture_bytes!(
                "ability-access-v8/management/ability_store_unavailable.setup_needed.reply.json"
            ),
            "ability_setup_declined" => {
                fixture_bytes!("ability-access-v8/management/ability_setup_declined.reply.json")
            }
            "ability_nothing_to_pick" => {
                fixture_bytes!("ability-access-v8/management/ability_nothing_to_pick.reply.json")
            }
            other => panic!("no reply {other}"),
        }
    };
    for (name, words, read_choices) in [
        ("operator_confirmation_declined", CALENDAR_DECLINED, false),
        (
            "presence_unavailable",
            "Calendar stays off: mac-garden couldn\u{2019}t finish the check. Try again.",
            false,
        ),
        (
            "ability_changed",
            "Calendar\u{2019}s choices changed on mac-garden. The page shows the new list; choose again.",
            true,
        ),
        (
            "setup_needed",
            "Calendar needs access on mac-garden first. Allow it there, then try again.",
            false,
        ),
        (
            "ability_setup_declined",
            "Calendar access was declined on mac-garden.",
            false,
        ),
        (
            "ability_nothing_to_pick",
            "Calendar stays off: mac-garden has no calendar to choose from.",
            false,
        ),
    ] {
        let mut draft = Abilities::default();
        draft.toggle(&list, CALENDAR);
        draft.pick(&list, CALENDAR, &choices, "calendar", WORK_1);
        let changes = draft.changes(&read(&list, &held));
        draft.start(&changes);
        assert!(draft.sending());
        let result = wire::switched(crate::wire::Op::AbilityAccessGrant, reply(name));
        assert_eq!(
            draft.finish_after(&changes[0], result, 0),
            Some(Finished {
                done: false,
                read_choices,
            }),
            "{name}"
        );
        let calendar = rows(&section(&read(&list, &held), &draft))[0].clone();
        assert_eq!(calendar.refused.as_deref(), Some(words), "{name}");
        assert_eq!(calendar.check, Check::On, "{name}: the person's tick stays");
        // Saving again tries again; changing the row clears the line.
        assert_eq!(draft.changes(&read(&list, &held)).len(), 1, "{name}");
        draft.pick(&list, CALENDAR, &choices, "calendar", WORK_2);
        assert_eq!(rows(&section(&read(&list, &held), &draft))[0].refused, None);
    }
    // Without lists that name what they list, the line names none.
    assert_eq!(
        refusal_words(
            &Refusal::NothingToPick,
            "Calendar",
            Some("mac-garden"),
            Asked::TurnOn,
            None
        ),
        "Calendar stays off: mac-garden has nothing to choose from."
    );
}

#[test]
fn a_refused_choices_read_stays_on_the_ticked_row_and_sends_nothing() {
    let list = list(false);
    let held = BTreeMap::from([(
        CALENDAR.to_owned(),
        ChoicesRead::Refused(Refusal::SetupNeeded),
    )]);
    let mut draft = Abilities::default();
    draft.toggle(&list, CALENDAR);
    let calendar = rows(&section(&read(&list, &held), &draft))[0].clone();
    assert_eq!(
        calendar.refused.as_deref(),
        Some("Calendar needs access on mac-garden first. Allow it there, then try again.")
    );
    assert_eq!(draft.pending(&read(&list, &held)), AbilitySave::default());
}

#[test]
fn a_finished_grant_reads_its_choices_again() {
    let list = list(false);
    let choices = choices("ungranted");
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices.clone()))]);
    let mut draft = Abilities::default();
    draft.toggle(&list, CALENDAR);
    draft.pick(&list, CALENDAR, &choices, "calendar", WORK_1);
    let changes = draft.changes(&read(&list, &held));
    assert_eq!(
        draft.finish_after(&changes[0], Ok(State::Granted), 0),
        None,
        "not sent"
    );
    draft.start(&changes);
    assert!(
        !draft.toggle(&list, CALENDAR),
        "no change while it is on its way"
    );
    assert!(!rows(&section(&read(&list, &held), &draft))[0].checkable);
    assert_eq!(
        draft.finish_after(&changes[0], Ok(State::Granted), 0),
        Some(Finished {
            done: true,
            read_choices: true,
        })
    );
}

#[test]
fn an_alfonso_elsewhere_or_a_list_not_read_shows_no_rows() {
    let held = BTreeMap::new();
    let elsewhere = Read {
        place: Place::Elsewhere,
        ..read(&[], &held)
    };
    let shown = section(&elsewhere, &Abilities::default());
    assert_eq!(shown.body, Body::Unread(NOT_READ_YET.into()));
    let unread = Read {
        list: None,
        failed: Some("Browser and Computer Use can\u{2019}t be reached right now."),
        ..read(&[], &held)
    };
    assert_eq!(
        section(&unread, &Abilities::default()).body,
        Body::Unread("Browser and Computer Use can\u{2019}t be reached right now.".into())
    );
    assert_eq!(
        section(&read(&[], &held), &Abilities::default()).body,
        Body::NoneInstalled
    );
}

/// One press on Save names every call it sends, abilities last; without an
/// ability change the operation is the plugins' own.
#[test]
fn saves_operation_names_every_call_abilities_last() {
    let switch = Switch {
        package: "@cortexkit/plugin-notion".into(),
        on: true,
        server: plugins::ServerDigest::None,
    };
    assert_eq!(
        save_operation(
            AGENT,
            None,
            std::slice::from_ref(&switch),
            &[],
            GrantItems::Absent
        ),
        plugins::save_operation(AGENT, None, std::slice::from_ref(&switch))
    );
    let revoke = Change {
        ability: CONTACTS.into(),
        kind: ChangeKind::Revoke,
    };
    let operation = save_operation(
        AGENT,
        None,
        &[switch],
        &[AbilityCall::One(revoke)],
        GrantItems::Absent,
    )
    .unwrap();
    assert_eq!(operation.kind, plugins::SAVE_KIND);
    let calls: Value = serde_json::from_str(&operation.choice).unwrap();
    let methods: Vec<&str> = calls
        .as_array()
        .unwrap()
        .iter()
        .map(|call| call["method"].as_str().unwrap())
        .collect();
    assert_eq!(methods, ["plugin_access.grant", "ability_access.revoke"]);
    assert_eq!(
        save_operation(AGENT, None, &[], &[], GrantItems::Absent),
        None
    );
}

#[test]
fn the_foot_waits_for_a_pick_and_names_the_check() {
    let samples: Value =
        serde_json::from_str(fixture!("agent-configuration-v1.5/samples.json")).unwrap();
    let fresh = crate::wire::agent_configuration::configuration(
        &serde_json::to_vec(&samples["fresh"]["reply"]).unwrap(),
    )
    .unwrap();
    let draft = Draft::new(fresh);
    let save = Save::default();
    let waiting = AbilitySave {
        changes: 0,
        sending: false,
        waiting: Some("Choose in \u{201c}Calendars it may read\u{201d} first.".into()),
        checks: false,
        blocked: None,
    };
    let foot = foot(
        Mode::Alfonso,
        &draft,
        &save,
        PluginSave::default(),
        &waiting,
    );
    assert!(!foot.can_save);
    assert_eq!(
        foot.note,
        Some((waiting.waiting.clone().unwrap().into(), false))
    );
    let ready = AbilitySave {
        changes: 1,
        sending: false,
        waiting: None,
        checks: true,
        blocked: None,
    };
    let foot = super::foot(Mode::Alfonso, &draft, &save, PluginSave::default(), &ready);
    assert!(foot.can_save);
    assert_eq!(foot.note, Some(("1 change".into(), false)));
    assert_eq!(foot.label, computer_check::verify_to(super::super::SAVE));
}

/// The pinned list recorded `name`: `unavailable` with four abilities that
/// can't run, one for each reason, the withdrawn one keeping its grant;
/// `unavailable-host` with one that can't run in this build.
fn unusable_list(name: &str) -> Vec<Ability> {
    listed(match name {
        "unavailable" => fixture_bytes!("ability-access-v8/management/list.unavailable.reply.json"),
        "unavailable-host" => {
            fixture_bytes!("ability-access-v8/management/list.unavailable-host.reply.json")
        }
        other => panic!("no list sample {other}"),
    })
    .unwrap()
}

/// `list` as a later read gives it, with each of `ids` unable to run for
/// `reason`, or able to run again for `None`.
fn listed_as(list: &[Ability], ids: &[&str], reason: Option<Unavailable>) -> Vec<Ability> {
    list.iter()
        .cloned()
        .map(|mut ability| {
            if ids.contains(&ability.ability.as_str()) {
                ability.unavailable = reason;
            }
            ability
        })
        .collect()
}

fn row_of<'a>(section: &'a Section, id: &str) -> &'a AbilityRow {
    rows(section)
        .iter()
        .find(|row| row.ability == id)
        .unwrap_or_else(|| panic!("no row {id}"))
}

/// The withdrawn version keeps its saved grant, which stays checked; with
/// choices read before it became unusable, it still says nothing it reads
/// and opens no list, so nothing about it can be edited. It may be turned
/// off, which is one revoke with no check, and that may be undone before
/// Save, which leaves nothing to send: never a grant. The rows with no
/// grant can't be ticked at all.
#[test]
fn an_unusable_ability_keeps_its_grant_checked_and_may_only_be_turned_off() {
    let list = unusable_list("unavailable");
    let before = choices("granted");
    let held = BTreeMap::from([(REVOKED.to_owned(), ChoicesRead::Read(before.clone()))]);
    let mut draft = Abilities::default();
    let shown = section(&read(&list, &held), &draft);
    assert_eq!(shown.count.as_deref(), Some("1 of 7 on"));
    let revoked = row_of(&shown, REVOKED);
    assert_eq!(revoked.check, Check::On, "the saved grant shows");
    assert!(revoked.checkable && !revoked.changed);
    assert_eq!((&revoked.reads, revoked.opens), (&None, false));
    assert_eq!((&revoked.lists, &revoked.note), (&None, &None));
    assert_eq!(
        revoked.unusable,
        Some(Unusable {
            why: "The publisher withdrew this version.".into(),
            remedy: Some("Remove it, or install a fixed version from the Catalog page."),
        })
    );
    assert!(!draft.open(&list, REVOKED), "its lists don't open");
    assert!(
        !draft.pick(&list, REVOKED, &before, "calendar", WORK_2),
        "nothing is picked for it"
    );
    assert_eq!(draft.pending(&read(&list, &held)), AbilitySave::default());

    for off in [CHANGED, UNENFORCEABLE, UNLISTED] {
        let row = row_of(&shown, off);
        assert_eq!((row.check, row.checkable), (Check::Off, false), "{off}");
        assert!(!draft.toggle(&list, off), "{off} can't be turned on");
    }
    // A state this app doesn't know can't be changed either.
    let mut unknown = list.clone();
    unknown[1].state = State::Other;
    let shown = section(&read(&unknown, &held), &draft);
    assert_eq!(row_of(&shown, REVOKED).check, Check::Greyed);
    assert!(!row_of(&shown, REVOKED).checkable);
    assert!(!draft.toggle(&unknown, REVOKED));

    assert!(draft.toggle(&list, REVOKED));
    let changes = draft.changes(&read(&list, &held));
    assert_eq!(
        changes,
        [Change {
            ability: REVOKED.into(),
            kind: ChangeKind::Revoke,
        }]
    );
    assert_eq!(
        changes[0].request(AGENT).op(),
        crate::wire::Op::AbilityAccessRevoke
    );
    let pending = draft.pending(&read(&list, &held));
    assert_eq!((pending.changes, pending.checks), (1, false));
    let shown = section(&read(&list, &held), &draft);
    let revoked = row_of(&shown, REVOKED);
    assert_eq!((revoked.check, revoked.checkable), (Check::Off, true));
    assert!(revoked.changed);

    assert!(draft.toggle(&list, REVOKED), "the turn-off is undone");
    assert!(draft.changes(&read(&list, &held)).is_empty());
    assert_eq!(draft.pending(&read(&list, &held)), AbilitySave::default());
    assert_eq!(
        row_of(&section(&read(&list, &held), &draft), REVOKED).check,
        Check::On
    );
}

/// Each reason in the pinned lists, and one newer than this app, says why
/// the ability can't run and, where the person can act, what to do.
#[test]
fn each_reason_an_ability_cant_run_says_why_and_what_to_do() {
    let held = BTreeMap::new();
    let draft = Abilities::default();
    let list = unusable_list("unavailable");
    let host = unusable_list("unavailable-host");
    let shown = section(&read(&list, &held), &draft);
    let host_shown = section(&read(&host, &held), &draft);
    fn words(row: &AbilityRow) -> Option<(&str, Option<&'static str>)> {
        row.unusable
            .as_ref()
            .map(|words| (words.why.as_ref(), words.remedy))
    }
    assert_eq!(
        words(row_of(&shown, CHANGED)),
        Some((
            "This ability is being replaced or removed on this computer. Try again in a moment.",
            None
        ))
    );
    assert_eq!(
        words(row_of(&host_shown, HOST)),
        Some((
            "Installed abilities aren\u{2019}t available in this build of Browser and Computer \
             Use.",
            Some("Use a built-in ability, or update Browser and Computer Use.")
        ))
    );
    assert_eq!(
        words(row_of(&shown, REVOKED)),
        Some((
            "The publisher withdrew this version.",
            Some("Remove it, or install a fixed version from the Catalog page.")
        ))
    );
    assert_eq!(
        words(row_of(&shown, UNLISTED)),
        Some((
            "The publisher doesn\u{2019}t list support for this computer\u{2019}s platform.",
            Some("Use this ability on a computer that it supports.")
        ))
    );
    assert_eq!(
        words(row_of(&shown, UNENFORCEABLE)),
        Some((
            "Browser and Computer Use can\u{2019}t enforce this ability\u{2019}s access limits \
             on this computer.",
            Some(
                "Use this ability on a computer where Browser and Computer Use can enforce its \
                 access limits."
            )
        ))
    );
    assert_eq!(
        unusable(Unavailable::Other),
        Unusable {
            why: "This ability can\u{2019}t be used right now.".into(),
            remedy: None,
        }
    );
    // A built-in ability, which can run, says none of it.
    assert_eq!(row_of(&shown, CALENDAR).unusable, None);
    assert_eq!(row_of(&host_shown, CALENDAR).unusable, None);
}

/// A turn-on and picks staged before an ability became unusable send
/// nothing while it is, even before the page forgets them, and once
/// forgotten they don't come back when it can run again. A pending
/// turn-off of a saved grant stays through both, and is the one change.
#[test]
fn staged_grants_are_forgotten_when_an_ability_becomes_unusable_and_a_turn_off_stays() {
    let mut base = list(true);
    base[2].state = State::Granted;
    let granted = choices("granted");
    let ungranted = choices("ungranted");
    let held = BTreeMap::from([
        (CALENDAR.to_owned(), ChoicesRead::Read(granted.clone())),
        (CONTACTS.to_owned(), ChoicesRead::Read(ungranted.clone())),
    ]);
    let mut draft = Abilities::default();
    // Calendar's picks changed, Contacts ticked on and picked, Reminders
    // turned off.
    assert!(draft.open(&base, CALENDAR));
    assert!(draft.pick(&base, CALENDAR, &granted, "calendar", WORK_2));
    assert!(draft.toggle(&base, CONTACTS));
    assert!(draft.pick(&base, CONTACTS, &ungranted, "calendar", WORK_1));
    assert!(draft.toggle(&base, REMINDERS));
    assert_eq!(draft.changes(&read(&base, &held)).len(), 3);
    let revoke = Change {
        ability: REMINDERS.into(),
        kind: ChangeKind::Revoke,
    };

    let all = [CALENDAR, CONTACTS, REMINDERS];
    let now = listed_as(&base, &all, Some(Unavailable::AbilityChanged));
    // A Save pressed before the page forgets sends the turn-off alone.
    assert_eq!(
        draft.changes(&read(&now, &held)),
        std::slice::from_ref(&revoke)
    );
    let pending = draft.pending(&read(&now, &held));
    assert_eq!((pending.changes, pending.checks), (1, false));
    let shown = section(&read(&now, &held), &draft);
    let calendar = row_of(&shown, CALENDAR);
    assert_eq!((calendar.check, &calendar.lists), (Check::On, &None));
    assert!(!calendar.changed);
    let contacts = row_of(&shown, CONTACTS);
    assert_eq!((contacts.check, contacts.checkable), (Check::Off, false));
    assert_eq!((&contacts.lists, &contacts.note), (&None, &None));
    assert_eq!(row_of(&shown, REMINDERS).check, Check::Off);
    assert!(row_of(&shown, REMINDERS).changed);

    assert!(draft.holds_stale(&now));
    assert!(draft.forget_stale(&now));
    assert!(!draft.holds_stale(&now));
    assert!(!draft.forget_stale(&now), "nothing more to forget");
    assert_eq!(
        draft.changes(&read(&now, &held)),
        std::slice::from_ref(&revoke)
    );

    let again = listed_as(&now, &all, None);
    assert_eq!(
        draft.changes(&read(&again, &held)),
        std::slice::from_ref(&revoke),
        "neither the turn-on nor the picks came back"
    );
    let shown = section(&read(&again, &held), &draft);
    assert_eq!(row_of(&shown, CALENDAR).lists, None, "its lists folded");
    assert_eq!(row_of(&shown, CONTACTS).check, Check::Off);
    assert_eq!(row_of(&shown, REMINDERS).check, Check::Off);
}

/// A refused grant is not offered again while its ability can't run, and
/// is forgotten with the turn-on; a refused turn-off stays on its row, to
/// be saved again.
#[test]
fn a_refused_grant_is_forgotten_when_unusable_and_a_refused_turn_off_stays() {
    let off = list(false);
    let ungranted = choices("ungranted");
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(ungranted.clone()))]);
    let mut draft = Abilities::default();
    draft.toggle(&off, CALENDAR);
    draft.pick(&off, CALENDAR, &ungranted, "calendar", WORK_1);
    let changes = draft.changes(&read(&off, &held));
    draft.start(&changes);
    draft.finish_after(&changes[0], Err(Refusal::Declined), 0);
    let now = listed_as(&off, &[CALENDAR], Some(Unavailable::PlatformUnlisted));
    assert_eq!(
        row_of(&section(&read(&now, &held), &draft), CALENDAR).refused,
        None
    );
    assert!(draft.changes(&read(&now, &held)).is_empty());
    assert!(draft.forget_stale(&now));
    let again = listed_as(&now, &[CALENDAR], None);
    let calendar = section(&read(&again, &held), &draft);
    let calendar = row_of(&calendar, CALENDAR);
    assert_eq!((calendar.check, &calendar.refused), (Check::Off, &None));
    assert!(draft.changes(&read(&again, &held)).is_empty());

    let on = list(true);
    let mut draft = Abilities::default();
    draft.toggle(&on, CALENDAR);
    let changes = draft.changes(&read(&on, &held));
    draft.start(&changes);
    draft.finish_after(&changes[0], Err(Refusal::Busy), 0);
    let now = listed_as(&on, &[CALENDAR], Some(Unavailable::AbilityVersionRevoked));
    assert!(!draft.holds_stale(&now));
    let calendar = section(&read(&now, &held), &draft);
    let calendar = row_of(&calendar, CALENDAR);
    assert_eq!(calendar.refused.as_deref(), Some(crate::wire::BUSY_WRITE));
    assert_eq!(draft.changes(&read(&now, &held)), changes);
}

/// A row a successful list no longer names loses everything staged for
/// it, a pending turn-off too; if it comes back, it starts from what the
/// list says of it. Rows still listed keep theirs.
#[test]
fn a_row_the_list_no_longer_names_loses_everything_staged_for_it() {
    let mut base = list(true);
    base[2].state = State::Granted;
    let granted = choices("granted");
    let ungranted = choices("ungranted");
    let held = BTreeMap::from([
        (CALENDAR.to_owned(), ChoicesRead::Read(granted.clone())),
        (CONTACTS.to_owned(), ChoicesRead::Read(ungranted.clone())),
    ]);
    let mut draft = Abilities::default();
    assert!(draft.open(&base, CALENDAR));
    assert!(draft.pick(&base, CALENDAR, &granted, "calendar", WORK_2));
    assert!(draft.toggle(&base, CONTACTS));
    assert!(draft.pick(&base, CONTACTS, &ungranted, "calendar", WORK_1));
    assert!(draft.toggle(&base, REMINDERS));
    let changes = draft.changes(&read(&base, &held));
    draft.start(&changes[..1]);
    draft.finish_after(&changes[0], Err(Refusal::Declined), 0);
    assert_eq!(draft.changes(&read(&base, &held)).len(), 3);

    let gone: Vec<Ability> = base
        .iter()
        .filter(|ability| ability.ability != CALENDAR && ability.ability != REMINDERS)
        .cloned()
        .collect();
    assert!(draft.holds_stale(&gone));
    assert!(draft.forget_stale(&gone));
    assert!(!draft.holds_stale(&gone));
    assert_eq!(
        draft.changes(&read(&gone, &held)).len(),
        1,
        "Contacts, still listed, keeps its turn-on"
    );

    let shown = section(&read(&base, &held), &draft);
    let calendar = row_of(&shown, CALENDAR);
    assert_eq!((calendar.check, &calendar.lists), (Check::On, &None));
    assert_eq!(calendar.refused, None);
    assert_eq!(row_of(&shown, REMINDERS).check, Check::On);
    assert_eq!(
        draft.changes(&read(&base, &held)),
        [Change {
            ability: CONTACTS.into(),
            kind: ChangeKind::Grant {
                picks: one(WORK_1),
                reach_digest: ungranted.reach_digest.clone(),
                changes: None,
            },
        }]
    );
}

/// `list` as a later read gives it, with each of `ids` at `version`.
fn replaced(list: &[Ability], ids: &[&str], version: &str) -> Vec<Ability> {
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

/// Calendar's picks changed and Reminders' saved grant turned off, then
/// the list gives both at 2.5.0, with no list between saying they were
/// being replaced; Contacts, ticked on and picked, stays at 1.0.0. Even
/// before the page forgets, and with the old choices still held, neither
/// replaced row sends anything or shows what was staged, and neither takes
/// a press. Once forgotten, Contacts' grant is the one change, and the
/// replaced rows start afresh at their new version.
#[test]
fn a_replaced_row_loses_everything_staged_for_it_and_sends_nothing_from_before() {
    let mut base = list(true);
    base[2].state = State::Granted;
    let granted = choices("granted");
    let ungranted = choices("ungranted");
    let held = BTreeMap::from([
        (CALENDAR.to_owned(), ChoicesRead::Read(granted.clone())),
        (CONTACTS.to_owned(), ChoicesRead::Read(ungranted.clone())),
    ]);
    let mut draft = Abilities::default();
    assert!(draft.open(&base, CALENDAR));
    assert!(draft.pick(&base, CALENDAR, &granted, "calendar", WORK_2));
    assert!(draft.toggle(&base, CONTACTS));
    assert!(draft.pick(&base, CONTACTS, &ungranted, "calendar", WORK_1));
    assert!(draft.toggle(&base, REMINDERS));
    assert_eq!(draft.changes(&read(&base, &held)).len(), 3);
    let contacts = Change {
        ability: CONTACTS.into(),
        kind: ChangeKind::Grant {
            picks: one(WORK_1),
            reach_digest: ungranted.reach_digest.clone(),
            changes: None,
        },
    };

    let now = replaced(&base, &[CALENDAR, REMINDERS], "2.5.0");
    assert_eq!(
        draft.changes(&read(&now, &held)),
        std::slice::from_ref(&contacts)
    );
    let shown = section(&read(&now, &held), &draft);
    for id in [CALENDAR, REMINDERS] {
        let row = row_of(&shown, id);
        assert_eq!((row.check, row.changed), (Check::On, false), "{id}");
        assert_eq!((&row.lists, &row.refused), (&None, &None), "{id}");
        assert!(!row.checkable && !row.opens, "{id}");
    }
    assert!(!draft.toggle(&now, REMINDERS), "a press on the old row");
    assert!(!draft.open(&now, CALENDAR));
    assert!(!draft.pick(&now, CALENDAR, &granted, "calendar", WORK_1));

    assert!(draft.holds_stale(&now));
    assert!(draft.forget_stale(&now));
    assert!(!draft.holds_stale(&now));
    assert!(!draft.forget_stale(&now), "nothing more to forget");
    assert_eq!(
        draft.changes(&read(&now, &held)),
        std::slice::from_ref(&contacts)
    );
    // Starting afresh at 2.5.0, Reminders may be turned off again.
    assert!(draft.toggle(&now, REMINDERS));
    assert_eq!(draft.changes(&read(&now, &held)).len(), 2);
    // A grant scope that changed with the version lists it off.
    let mut off = now.clone();
    off[0].state = State::None;
    assert_eq!(
        row_of(&section(&read(&off, &held), &draft), CALENDAR).check,
        Check::Off
    );
}

/// Choices read for another version than the list's, which the list
/// didn't settle, show nothing they would read and send nothing. Under a
/// saved grant and under a ticked row alike the row says the ability
/// changed; the grant may still be turned off, which is one revoke, and
/// then the words go.
#[test]
fn choices_for_another_version_say_it_changed_and_a_grant_may_still_be_turned_off() {
    let changed =
        "Calendar changed on this computer. Reopen this page to check what it can access.";
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Outdated)]);
    let on = list(true);
    let mut draft = Abilities::default();
    let shown = section(&read(&on, &held), &draft);
    let calendar = row_of(&shown, CALENDAR);
    assert_eq!((calendar.check, calendar.checkable), (Check::On, true));
    assert_eq!(calendar.refused.as_deref(), Some(changed));
    assert_eq!((&calendar.reads, calendar.opens), (&None, false));
    assert_eq!(draft.pending(&read(&on, &held)), AbilitySave::default());
    assert!(draft.toggle(&on, CALENDAR));
    assert_eq!(
        draft.changes(&read(&on, &held)),
        [Change {
            ability: CALENDAR.into(),
            kind: ChangeKind::Revoke,
        }]
    );
    assert_eq!(
        row_of(&section(&read(&on, &held), &draft), CALENDAR).refused,
        None
    );

    let off = list(false);
    let mut draft = Abilities::default();
    assert!(draft.toggle(&off, CALENDAR));
    let calendar = section(&read(&off, &held), &draft);
    let calendar = row_of(&calendar, CALENDAR);
    assert_eq!(calendar.refused.as_deref(), Some(changed));
    assert_eq!((&calendar.lists, &calendar.note), (&None, &None));
    assert!(draft.changes(&read(&off, &held)).is_empty());
    assert_eq!(draft.pending(&read(&off, &held)).waiting, None);
}

/// `read` of `list` as the paired computer named `name` gave it, where a
/// check may change while `switchable`.
fn paired<'a>(
    list: &'a [Ability],
    held: &'a BTreeMap<String, ChoicesRead>,
    name: Option<&'a str>,
    switchable: bool,
) -> Read<'a> {
    Read {
        place: Place::Paired { name, switchable },
        ..read(list, held)
    }
}

/// A paired computer's abilities stand under a heading that names it, or
/// says another computer when it has no name to show, and so does the line
/// that says none is installed there. This computer's keep their own.
#[test]
fn a_paired_computers_abilities_are_headed_by_its_name_or_as_another_computer() {
    let held = BTreeMap::new();
    let draft = Abilities::new();
    let granted = list(true);
    for (name, heading, none) in [
        (
            Some("Workshop"),
            "Abilities on Workshop",
            "No ability is installed on Workshop yet.",
        ),
        (
            None,
            "Abilities on another computer",
            "No ability is installed on another computer yet.",
        ),
        (
            Some("  "),
            "Abilities on another computer",
            "No ability is installed on another computer yet.",
        ),
    ] {
        let shown = section(&paired(&granted, &held, name, true), &draft);
        assert_eq!(shown.heading, heading);
        assert_eq!(rows(&shown).len(), 3);
        assert_eq!(shown.count.as_deref(), Some("1 of 3 on"));
        let empty = section(&paired(&[], &held, name, true), &draft);
        assert_eq!(
            (empty.heading.as_str(), empty.body),
            (heading, Body::NoneOn(none.into()))
        );
    }
    let here = section(&read(&[], &held), &draft);
    assert_eq!(
        (here.heading.as_str(), here.body),
        (ON_THIS_COMPUTER, Body::NoneInstalled)
    );
    let unread = section(
        &Read {
            place: Place::Elsewhere,
            ..read(&granted, &held)
        },
        &draft,
    );
    assert_eq!(unread.heading, ON_THIS_COMPUTER);
    assert_eq!(unread.body, Body::Unread(NOT_READ_YET.into()));
}

/// While the paired computer doesn't share the changes, or the list is from
/// an earlier link or offers, its rows stay in sight as listed, with what an
/// on one reads, and nothing on them takes a press.
#[test]
fn a_paired_list_whose_changes_are_not_shared_stays_in_sight_and_changes_nothing() {
    let granted = list(true);
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Read(choices("granted")))]);
    let draft = Abilities::new();
    let shown = section(&paired(&granted, &held, Some("Workshop"), false), &draft);
    for row in rows(&shown) {
        assert!(!row.checkable && !row.opens, "{}", row.ability);
        assert_eq!(row.lists, None);
    }
    let calendar = row_of(&shown, CALENDAR);
    assert_eq!(calendar.check, Check::On);
    assert_eq!(calendar.reads.as_deref(), Some("Reads: Work \u{b7} 1"));
    let shown = section(&paired(&granted, &held, Some("Workshop"), true), &draft);
    let calendar = row_of(&shown, CALENDAR);
    assert!(calendar.checkable && calendar.opens);
}

/// A paired computer's row says why an ability can't run there by that
/// computer's name, and nothing of what the person could do on this one.
#[test]
fn a_paired_ability_that_cant_run_says_why_by_its_computers_name_with_no_remedy() {
    let held = BTreeMap::new();
    let draft = Abilities::new();
    let list = unusable_list("unavailable");
    let host = unusable_list("unavailable-host");
    let shown = section(&paired(&list, &held, Some("Workshop"), true), &draft);
    let host_shown = section(&paired(&host, &held, None, true), &draft);
    let words = |row: &AbilityRow| row.unusable.clone().expect("why it can't run");
    for (row, why) in [
        (
            row_of(&shown, CHANGED),
            "This ability is being replaced or removed on Workshop. Try again in a moment.",
        ),
        (
            row_of(&shown, REVOKED),
            "The publisher withdrew this version.",
        ),
        (
            row_of(&shown, UNLISTED),
            "The publisher doesn\u{2019}t list support for Workshop\u{2019}s platform.",
        ),
        (
            row_of(&shown, UNENFORCEABLE),
            "Browser and Computer Use can\u{2019}t enforce this ability\u{2019}s access limits on \
             Workshop.",
        ),
        (
            row_of(&host_shown, HOST),
            "Installed abilities aren\u{2019}t available in this build of Browser and Computer \
             Use.",
        ),
    ] {
        assert_eq!(
            words(row),
            Unusable {
                why: why.into(),
                remedy: None,
            },
            "{}",
            row.ability
        );
    }
    assert_eq!(
        unusable_on(Unavailable::PlatformUnlisted, None).why,
        "The publisher doesn\u{2019}t list support for another computer\u{2019}s platform."
    );
    // The saved grant of the withdrawn version may still be turned off.
    assert!(row_of(&shown, REVOKED).checkable);
}

/// A refusal on a paired computer's row names that computer for what is
/// installed and admitted there, and this computer for the check the
/// person passes here. One that needs access set up there says only that.
#[test]
fn a_paired_refusal_names_the_computer_the_ability_is_on_and_this_one_for_the_check() {
    let on_workshop = |refusal: &Refusal, asked: Asked| {
        refusal_words_on(
            refusal,
            "Calendar",
            (Some("mac-garden"), Some("Workshop")),
            asked,
            Some("calendar"),
        )
    };
    for (refusal, words) in [
        (
            Refusal::NotInstalled,
            "Calendar isn\u{2019}t installed on Workshop any more, so it stays off.",
        ),
        (
            Refusal::NotAdmitted,
            "Calendar stays off: Workshop didn\u{2019}t let this app change abilities.",
        ),
        (
            Refusal::SetupNeeded,
            "Calendar needs access on Workshop first.",
        ),
        (
            Refusal::SetupDeclined,
            "Calendar access was declined on Workshop.",
        ),
        (
            Refusal::NothingToPick,
            "Calendar stays off: Workshop has no calendar to choose from.",
        ),
        (
            Refusal::Changed,
            "Calendar\u{2019}s choices changed on Workshop. The page shows the new list; choose \
             again.",
        ),
        (Refusal::Declined, CALENDAR_DECLINED),
        (
            Refusal::CheckUnavailable,
            "Calendar stays off: mac-garden couldn\u{2019}t finish the check. Try again.",
        ),
    ] {
        assert_eq!(on_workshop(&refusal, Asked::TurnOn), words, "{refusal:?}");
    }
    assert_eq!(
        refusal_words_on(
            &Refusal::NotAdmitted,
            "Calendar",
            (None, None),
            Asked::TurnOff,
            None
        ),
        "Calendar stays on: another computer didn\u{2019}t let this app change abilities."
    );
    // This computer's own rows keep their words.
    assert_eq!(
        refusal_words(
            &Refusal::SetupNeeded,
            "Calendar",
            Some("mac-garden"),
            Asked::TurnOn,
            None
        ),
        "Calendar needs access on mac-garden first. Allow it there, then try again."
    );
    assert_eq!(
        refusal_words(
            &Refusal::NotAdmitted,
            "Calendar",
            Some("mac-garden"),
            Asked::TurnOn,
            None
        ),
        "Calendar stays off: this computer didn\u{2019}t let this app change abilities."
    );
}

/// An ability on a paired computer whose choices answer that it needs
/// access set up there says so under its row, saved grant or ticked, and
/// offers nothing to pick or grant from it. This computer's saved grant
/// with the same answer says nothing.
#[test]
fn a_paired_ability_that_needs_setup_there_offers_nothing_to_pick() {
    let setup = ChoicesRead::Refused(Refusal::SetupNeeded);
    let granted = list(true);
    let held = BTreeMap::from([(CALENDAR.to_owned(), setup.clone())]);
    let draft = Abilities::new();
    let shown = section(&paired(&granted, &held, Some("Workshop"), true), &draft);
    let calendar = row_of(&shown, CALENDAR);
    assert_eq!(
        calendar.refused.as_deref(),
        Some("Calendar needs access on Workshop first.")
    );
    assert_eq!(
        (&calendar.reads, calendar.opens, &calendar.lists),
        (&None, false, &None)
    );
    let here = section(&read(&granted, &held), &draft);
    assert_eq!(row_of(&here, CALENDAR).refused, None);

    let none = list(false);
    let held = BTreeMap::from([(CALENDAR.to_owned(), setup)]);
    let mut draft = Abilities::new();
    assert!(draft.toggle(&none, CALENDAR));
    let read = paired(&none, &held, Some("Workshop"), true);
    let calendar = section(&read, &draft);
    let calendar = row_of(&calendar, CALENDAR);
    assert_eq!(
        calendar.refused.as_deref(),
        Some("Calendar needs access on Workshop first.")
    );
    assert_eq!((&calendar.lists, &calendar.note), (&None, &None));
    assert!(draft.changes(&read).is_empty());
    assert_eq!(draft.pending(&read).waiting, None);
}

/// Choices that answered for another version than the paired list's say
/// the ability changed on that computer.
#[test]
fn outdated_choices_on_a_paired_computer_name_it() {
    let granted = list(true);
    let held = BTreeMap::from([(CALENDAR.to_owned(), ChoicesRead::Outdated)]);
    let draft = Abilities::new();
    let shown = section(&paired(&granted, &held, Some("Workshop"), true), &draft);
    assert_eq!(
        row_of(&shown, CALENDAR).refused.as_deref(),
        Some("Calendar changed on Workshop. Reopen this page to check what it can access.")
    );
    let here = section(&read(&granted, &held), &draft);
    assert_eq!(
        row_of(&here, CALENDAR).refused.as_deref(),
        Some("Calendar changed on this computer. Reopen this page to check what it can access.")
    );
}
