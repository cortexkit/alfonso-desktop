//! Save's ability changes as one grant of several abilities, under a list
//! that gives `grant_items`, against the pre-tag samples in
//! `fixtures/ability-access-pretag-b56a756c`: every grant in one call in
//! the list's order, revokes after it; too many grants, or a limit this app
//! can't read, send nothing and say why in the foot.

use serde_json::json;

use super::*;
use crate::wire::ability_access::listing;

const DIGEST: &str = "sha256:c908b2c2651bcb32947090fee432bee84a4eb56845818b7fe41d2c3e5a65b52c";
const CONTACTS_DIGEST: &str = "sha256:contacts";
const REMINDERS_DIGEST: &str =
    "sha256:f748c13841eb8418d14ee59627008a50039d5620b7ac3b2b5d4b884b72aa249a";
const FAMILY: &str = "g-family";
const SHOPPING: &str = "s28a7eb3f1073a3efbf2456b9";

/// The pre-tag list with Calendar on, which gives `grant_items.max` 16.
pub(super) fn pretag_list() -> Vec<Ability> {
    let listed = listing(fixture_bytes!(
        "ability-access-pretag-b56a756c/management/list.granted.reply.json"
    ))
    .unwrap();
    assert_eq!(listed.grant_items, GrantItems::Max(16));
    listed.abilities
}

/// Choices for `ability`, shaped as Calendar's pinned ones, with one list
/// `key` offering the one option `option`.
pub(super) fn choices_for(
    ability: &str,
    title: &str,
    key: &str,
    option: &str,
    digest: &str,
) -> Choices {
    let mut value: Value = serde_json::from_slice(fixture_bytes!(
        "ability-access-v8/management/choices.ungranted.reply.json"
    ))
    .unwrap();
    let result = &mut value["result"];
    result["ability"] = json!(ability);
    result["title"] = json!(title);
    result["reach_digest"] = json!(digest);
    result["sections"][0]["key"] = json!(key);
    result["sections"][0]["options"] = json!([{"id": option, "label": "Home"}]);
    chosen(&serde_json::to_vec(&value).unwrap()).unwrap()
}

/// What each ability may reach: Calendar as it is on, Contacts and
/// Reminders as offered.
pub(super) fn held() -> BTreeMap<String, ChoicesRead> {
    BTreeMap::from([
        (CALENDAR.to_owned(), ChoicesRead::Read(choices("granted"))),
        (
            CONTACTS.to_owned(),
            ChoicesRead::Read(choices_for(
                CONTACTS,
                "Contacts",
                "group",
                FAMILY,
                CONTACTS_DIGEST,
            )),
        ),
        (
            REMINDERS.to_owned(),
            ChoicesRead::Read(choices_for(
                REMINDERS,
                "Reminders",
                "list",
                SHOPPING,
                REMINDERS_DIGEST,
            )),
        ),
    ])
}

pub(super) fn read_ref<'a>(held: &'a BTreeMap<String, ChoicesRead>, id: &str) -> &'a Choices {
    match held.get(id) {
        Some(ChoicesRead::Read(choices)) => choices,
        other => panic!("no choices for {id}: {other:?}"),
    }
}

/// `read` with what the list said of grants of several abilities.
pub(super) fn under<'a>(
    list: &'a [Ability],
    held: &'a BTreeMap<String, ChoicesRead>,
    grant_items: GrantItems,
) -> Read<'a> {
    Read {
        grant_items,
        ..read(list, held)
    }
}

/// Contacts and Reminders turned on, each with its one option picked.
pub(super) fn turn_on_two(
    draft: &mut Abilities,
    list: &[Ability],
    held: &BTreeMap<String, ChoicesRead>,
) {
    for (id, key, option) in [(CONTACTS, "group", FAMILY), (REMINDERS, "list", SHOPPING)] {
        assert!(draft.toggle(list, id), "{id}");
        assert!(
            draft.pick(list, id, read_ref(held, id), key, option),
            "{id}"
        );
    }
}

/// Calendar, which is on, made to read Work · 2 as well.
pub(super) fn edit_calendar(
    draft: &mut Abilities,
    list: &[Ability],
    held: &BTreeMap<String, ChoicesRead>,
) {
    assert!(draft.show_lists(list, CALENDAR));
    assert!(draft.pick(list, CALENDAR, read_ref(held, CALENDAR), "calendar", WORK_2));
}

fn grant(ability: &str, picks: Value, digest: &str) -> Value {
    json!({"ability": ability, "picks": picks, "reach_digest": digest})
}

/// The abilities each call names, in its order.
pub(super) fn named(calls: &[AbilityCall]) -> Vec<Vec<&str>> {
    calls
        .iter()
        .map(|call| {
            call.changes()
                .iter()
                .map(|change| change.ability.as_str())
                .collect()
        })
        .collect()
}

/// Under a list that gives `grant_items`, a turn-on and a change of what an
/// on ability reads go in one grant naming them all, in the list's order,
/// never split; a revoke goes alone, after it. Under an older list each
/// goes alone, in the list's order, as before.
#[test]
fn every_grant_goes_in_one_call_in_the_lists_order_and_revokes_after_it() {
    let list = pretag_list();
    let held = held();
    let mut draft = Abilities::new();
    turn_on_two(&mut draft, &list, &held);
    edit_calendar(&mut draft, &list, &held);
    let batched = under(&list, &held, GrantItems::Max(16));
    let calls = draft.calls(&batched).unwrap();
    assert_eq!(named(&calls), [[CALENDAR, CONTACTS, REMINDERS]]);
    assert!(matches!(calls[0], AbilityCall::Grants(_)));
    let request = calls[0].request(AGENT);
    assert_eq!(request.op(), crate::wire::Op::AbilityAccessGrant);
    assert_eq!(
        request.params(),
        &json!({
            "agent_id": AGENT,
            "items": [
                grant(CALENDAR, json!({"calendar": [WORK_1, WORK_2]}), DIGEST),
                grant(CONTACTS, json!({"group": [FAMILY]}), CONTACTS_DIGEST),
                grant(REMINDERS, json!({"list": [SHOPPING]}), REMINDERS_DIGEST),
            ],
        })
    );
    let pending = draft.pending(&batched);
    assert_eq!(
        (pending.changes, pending.checks, pending.blocked),
        (3, true, None)
    );
    // The same draft under an older list: one call for each, in its order.
    let older = draft.calls(&read(&list, &held)).unwrap();
    assert_eq!(named(&older), [[CALENDAR], [CONTACTS], [REMINDERS]]);
    assert!(older.iter().all(|call| matches!(call, AbilityCall::One(_))));
    // Turning Calendar off instead: the grants go first, in one call, then
    // the revoke, though Calendar comes first in the list.
    assert!(draft.toggle(&list, CALENDAR));
    let calls = draft.calls(&batched).unwrap();
    assert_eq!(named(&calls), [vec![CONTACTS, REMINDERS], vec![CALENDAR]]);
    assert_eq!(
        calls[1],
        AbilityCall::One(Change {
            ability: CALENDAR.into(),
            kind: ChangeKind::Revoke,
        })
    );
    // A single grant goes in the same form.
    let mut one = Abilities::new();
    edit_calendar(&mut one, &list, &held);
    let calls = one.calls(&batched).unwrap();
    assert!(matches!(calls.as_slice(), [AbilityCall::Grants(grants)] if grants.len() == 1));
}

fn grant_of(ability: String) -> Change {
    Change {
        ability,
        kind: ChangeKind::Grant {
            picks: one(WORK_1),
            reach_digest: DIGEST.into(),
            changes: None,
        },
    }
}

/// More grants than one call takes send nothing: the foot says how many
/// one Save may turn on or update, as a warning, and Save takes no press.
/// Revokes don't count, and as many grants as it takes go.
#[test]
fn more_grants_than_one_call_takes_send_nothing_and_say_how_many() {
    let list = pretag_list();
    let held = held();
    let mut draft = Abilities::new();
    turn_on_two(&mut draft, &list, &held);
    let over = under(&list, &held, GrantItems::Max(1));
    assert_eq!(draft.calls(&over), Err(Blocked::TooMany(1)));
    let pending = draft.pending(&over);
    let words = "Turn on or update at most 1 ability in one save.";
    assert_eq!(pending.blocked.as_deref(), Some(words));
    assert_eq!((pending.changes, pending.checks), (2, true));
    let samples: Value =
        serde_json::from_str(fixture!("agent-configuration-v1.5/samples.json")).unwrap();
    let fresh = crate::wire::agent_configuration::configuration(
        &serde_json::to_vec(&samples["fresh"]["reply"]).unwrap(),
    )
    .unwrap();
    let page = Draft::new(fresh);
    let shown = foot(
        Mode::Alfonso,
        &page,
        &Save::default(),
        PluginSave::default(),
        &pending,
    );
    assert!(!shown.can_save);
    assert_eq!(shown.note, Some((words.into(), true)));
    // Under a limit of 2 the same draft saves.
    let within = draft.pending(&under(&list, &held, GrantItems::Max(2)));
    assert_eq!(within.blocked, None);
    let shown = foot(
        Mode::Alfonso,
        &page,
        &Save::default(),
        PluginSave::default(),
        &within,
    );
    assert!(shown.can_save);
    assert_eq!(shown.note, Some(("2 changes".into(), false)));

    let grants: Vec<Change> = (0..17)
        .map(|n| grant_of(format!("@acme/ability-{n}")))
        .collect();
    assert_eq!(
        plan(&grants, GrantItems::Max(16)),
        Err(Blocked::TooMany(16))
    );
    assert_eq!(
        blocked_words(Blocked::TooMany(16), Place::Here),
        "Turn on or update at most 16 abilities in one save."
    );
    let sixteen = plan(&grants[..16], GrantItems::Max(16)).unwrap();
    assert_eq!(sixteen.len(), 1);
    assert_eq!(sixteen[0].changes(), &grants[..16]);
    let revokes: Vec<Change> = (0..17)
        .map(|n| Change {
            ability: format!("@acme/ability-{n}"),
            kind: ChangeKind::Revoke,
        })
        .collect();
    assert_eq!(plan(&revokes, GrantItems::Max(16)).unwrap().len(), 17);
}

/// A list whose `grant_items` this app can't read sends no grant at all: a
/// Save with one, even beside a revoke, sends nothing, and the foot names
/// the computer whose Browser and Computer Use gave the limit. A Save of
/// revokes alone still goes, each alone.
#[test]
fn an_unreadable_limit_stops_a_save_with_a_grant_but_not_one_of_revokes() {
    let list = pretag_list();
    let held = held();
    let mut mixed = Abilities::new();
    assert!(mixed.toggle(&list, CALENDAR));
    turn_on_two(&mut mixed, &list, &held);
    let unreadable = under(&list, &held, GrantItems::Unreadable);
    assert_eq!(mixed.calls(&unreadable), Err(Blocked::Unreadable));
    assert_eq!(
        mixed.pending(&unreadable).blocked.as_deref(),
        Some(
            "Can\u{2019}t save. Browser and Computer Use on this computer gave a limit this app \
             can\u{2019}t read."
        )
    );
    let there = Read {
        place: Place::Paired {
            name: Some("Workshop"),
            switchable: true,
        },
        ..under(&list, &held, GrantItems::Unreadable)
    };
    assert_eq!(
        mixed.pending(&there).blocked.as_deref(),
        Some(
            "Can\u{2019}t save. Browser and Computer Use on Workshop gave a limit this app \
             can\u{2019}t read."
        )
    );
    let mut revoke = Abilities::new();
    assert!(revoke.toggle(&list, CALENDAR));
    assert_eq!(revoke.pending(&unreadable).blocked, None);
    assert_eq!(
        revoke.calls(&unreadable).unwrap(),
        [AbilityCall::One(Change {
            ability: CALENDAR.into(),
            kind: ChangeKind::Revoke,
        })]
    );
}

/// The press names what the list said of grants of several abilities
/// beside the calls, so a press made under another limit does nothing; a
/// list that says nothing leaves the operation as it was.
#[test]
fn the_press_names_the_limit_beside_the_calls() {
    let list = pretag_list();
    let held = held();
    let mut draft = Abilities::new();
    turn_on_two(&mut draft, &list, &held);
    let calls = draft
        .calls(&under(&list, &held, GrantItems::Max(16)))
        .unwrap();
    let operation = save_operation(AGENT, None, &[], &calls, GrantItems::Max(16)).unwrap();
    assert_eq!(operation.kind, plugins::SAVE_KIND);
    assert_eq!(
        operation.target,
        format!("{:?}", (AGENT, GrantItems::Max(16)))
    );
    let bodies: Value = serde_json::from_str(&operation.choice).unwrap();
    assert_eq!(
        bodies,
        json!([{
            "method": "ability_access.grant",
            "params": {
                "agent_id": AGENT,
                "items": [
                    grant(CONTACTS, json!({"group": [FAMILY]}), CONTACTS_DIGEST),
                    grant(REMINDERS, json!({"list": [SHOPPING]}), REMINDERS_DIGEST),
                ],
            },
        }])
    );
    let other = save_operation(AGENT, None, &[], &calls, GrantItems::Max(8)).unwrap();
    assert_eq!(other.choice, operation.choice);
    assert_ne!(other, operation);
    let older = save_operation(
        AGENT,
        None,
        &[],
        &draft.calls(&read(&list, &held)).unwrap(),
        GrantItems::Absent,
    )
    .unwrap();
    assert_eq!(older.target, AGENT);
}

#[test]
fn a_refused_batch_keeps_every_change_and_explains_only_named_rows() {
    let list = pretag_list();
    let held = held();
    let mut draft = Abilities::new();
    edit_calendar(&mut draft, &list, &held);
    turn_on_two(&mut draft, &list, &held);
    let batched = under(&list, &held, GrantItems::Max(16));
    let calls = draft.calls(&batched).unwrap();
    let changes = calls[0].changes().to_vec();
    draft.start(&changes);
    assert!(draft.sending());
    draft.refuse_batch(
        &changes,
        &Refusal::Changed,
        &[CALENDAR.into(), REMINDERS.into()],
    );
    assert!(!draft.sending());
    let shown = section(&batched, &draft);
    assert_eq!(
        row_of(&shown, CALENDAR).refused.as_deref(),
        Some(
            "Calendar\u{2019}s choices changed on mac-garden. The page shows the new list; choose \
             again."
        )
    );
    let reminders = row_of(&shown, REMINDERS);
    assert_eq!(
        reminders.refused.as_deref(),
        Some("Nothing was saved. Check this one too.")
    );
    assert_eq!(reminders.check, Check::On);
    assert_eq!(row_of(&shown, CONTACTS).refused, None);
    assert_eq!(draft.calls(&batched).unwrap(), calls);
}

/// A refused change of what an ability that is on reads says it keeps its
/// previous settings, never that it stays off; with no answer to read, it
/// says the change couldn't be confirmed. A refused turn-on still stays
/// off.
#[test]
fn a_refused_change_of_what_an_on_ability_reads_never_says_it_stays_off() {
    let list = pretag_list();
    let held = held();
    let batched = under(&list, &held, GrantItems::Max(16));
    for (refusal, words) in [
        (
            Refusal::Declined,
            "Calendar keeps its previous settings. Verifying it\u{2019}s you didn\u{2019}t \
             complete.",
        ),
        (
            Refusal::NotSaved,
            "Calendar keeps its previous settings: Browser and Computer Use couldn\u{2019}t save \
             the change. Try again.",
        ),
        (
            Refusal::Unknown("No answer came.".into()),
            "No answer came. Couldn\u{2019}t confirm the changes to Calendar.",
        ),
    ] {
        let mut draft = Abilities::new();
        edit_calendar(&mut draft, &list, &held);
        turn_on_two(&mut draft, &list, &held);
        let calls = draft.calls(&batched).unwrap();
        let changes = calls[0].changes().to_vec();
        draft.start(&changes);
        for change in &changes {
            draft.finish_after(change, Err(refusal.clone()), 0);
        }
        let shown = section(&batched, &draft);
        assert_eq!(
            row_of(&shown, CALENDAR).refused.as_deref(),
            Some(words),
            "{refusal:?}"
        );
        assert!(
            !row_of(&shown, CALENDAR)
                .refused
                .as_deref()
                .unwrap()
                .contains("stays off")
        );
        if refusal == Refusal::Declined {
            assert_eq!(
                row_of(&shown, REMINDERS).refused.as_deref(),
                Some("Reminders stays off. Verifying it\u{2019}s you didn\u{2019}t complete.")
            );
        }
    }
}

#[test]
fn a_save_too_long_for_one_check_says_how_many_to_save() {
    let words = |max| batch_refusal_words(&Refusal::TooMany(max), None, Place::Here);
    assert_eq!(
        words(3),
        "Nothing was saved. Turn on or update at most 3 abilities in one save."
    );
    assert_eq!(
        words(1),
        "Nothing was saved. Turn on or update one ability in one save."
    );
}

#[test]
fn a_list_cannot_confirm_new_picks_for_an_ability_that_was_already_on() {
    let list = pretag_list();
    let held = held();
    let mut draft = Abilities::new();
    edit_calendar(&mut draft, &list, &held);
    turn_on_two(&mut draft, &list, &held);
    let calls = draft
        .calls(&under(&list, &held, GrantItems::Max(16)))
        .unwrap();
    let before = BatchBefore::new(calls[0].changes(), &list).unwrap();
    assert_eq!(before.checked(Some(&list)), Checked::NotSaved);
    let mut after = list;
    for row in &mut after {
        row.state = State::Granted;
    }
    assert_eq!(
        before.checked(Some(&after)),
        Checked::Unknown,
        "the list doesn't give Calendar's picks"
    );
    assert_eq!(before.checked(None), Checked::Unknown);
}
