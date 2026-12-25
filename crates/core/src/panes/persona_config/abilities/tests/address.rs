//! An ability that takes one typed email address: what its row shows, and
//! how the text goes from the draft to the grant. The lists, choices and
//! refusals are made up (`fixtures/ability-mail-address-made-up`).

use super::*;
use crate::wire::ability_access::{Listing, listing, switched};

const MAIL_ADDRESS: &str = "@cortexkit/ability-mail-address";
const ADDRESS: &str = "address";
const BILLING: &str = "billing@example.com";

struct Known;

impl Fonsos for Known {
    fn name_of(&self, agent: &str) -> Option<&str> {
        (agent == "lin-agent").then_some("Lin")
    }
}

fn listed_as(granted: bool) -> Listing {
    listing(if granted {
        fixture_bytes!("ability-mail-address-made-up/list.granted.json")
    } else {
        fixture_bytes!("ability-mail-address-made-up/list.none.json")
    })
    .unwrap()
}

fn offered(name: &str) -> Choices {
    chosen(match name {
        "ungranted" => fixture_bytes!("ability-mail-address-made-up/choices.ungranted.json"),
        "granted" => fixture_bytes!("ability-mail-address-made-up/choices.granted.json"),
        "not_running" => fixture_bytes!("ability-mail-address-made-up/choices.not_running.json"),
        "unknown_kind" => {
            fixture_bytes!("ability-mail-address-made-up/choices.unknown_kind.json")
        }
        other => panic!("no made-up choices {other}"),
    })
    .unwrap()
}

fn holding(choices: Choices) -> BTreeMap<String, ChoicesRead> {
    BTreeMap::from([(MAIL_ADDRESS.to_owned(), ChoicesRead::Read(choices))])
}

fn refusal(body: &[u8]) -> Refusal {
    switched(crate::wire::Op::AbilityAccessGrant, body).unwrap_err()
}

fn taken() -> Refusal {
    refusal(fixture_bytes!(
        "ability-mail-address-made-up/address_taken.json"
    ))
}

fn invalid() -> Refusal {
    refusal(fixture_bytes!(
        "ability-mail-address-made-up/address_invalid.json"
    ))
}

fn row_with(read: &Read<'_>, draft: &Abilities) -> AbilityRow {
    row_of(&section(read, draft), MAIL_ADDRESS).clone()
}

fn field(row: &AbilityRow) -> &Field {
    match row.lists.as_ref().and_then(|lists| lists[0].entry.as_ref()) {
        Some(Entry::Field(field)) => field,
        other => panic!("no field: {other:?}"),
    }
}

/// Ticked, the row has an empty field and Save waits for an address; typed,
/// it is one change, whose grant sends the text itself without the white
/// space around it and the digest as it was read.
#[test]
fn a_typed_address_is_one_change_that_sends_the_text_itself() {
    let list = listed_as(false).abilities;
    let read_as = offered("ungranted");
    let held = holding(read_as.clone());
    let read = read(&list, &held);
    let mut draft = Abilities::new();
    assert!(draft.toggle(&list, MAIL_ADDRESS));
    let shown = row_with(&read, &draft);
    let empty = field(&shown);
    assert_eq!((empty.text.as_str(), empty.editable), ("", true));
    assert_eq!(empty.max_bytes, Some(254));
    assert_eq!(
        empty.hint.as_deref(),
        Some("The Fonso gets mail to this address when it arrives in Mail.")
    );
    assert_eq!(
        draft.pending(&read).waiting.as_deref(),
        Some("Enter an email address first.")
    );
    // White space alone is no address.
    assert!(draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, "  "));
    assert_eq!(draft.changes(&read), []);
    assert_eq!(
        draft.pending(&read).waiting.as_deref(),
        Some("Enter an email address first.")
    );

    let text = format!(" {BILLING} ");
    assert!(draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, &text));
    assert!(!draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, &text));
    assert_eq!(field(&row_with(&read, &draft)).text, text, "as typed");
    let pending = draft.pending(&read);
    assert_eq!((pending.changes, pending.checks), (1, true));
    assert_eq!(pending.waiting, None);
    let changes = draft.changes(&read);
    assert_eq!(
        changes,
        [Change {
            ability: MAIL_ADDRESS.into(),
            kind: ChangeKind::Grant {
                picks: Selections::from([(ADDRESS.into(), vec![BILLING.into()])]),
                reach_digest: read_as.reach_digest.clone(),
                changes: None,
            },
        }]
    );
    draft.start(&changes);
    assert!(!field(&row_with(&read, &draft)).editable, "on its way");
    assert!(!draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, "x"));
}

/// No more than the section takes stands in the draft.
#[test]
fn a_text_longer_than_the_limit_is_cut() {
    let list = listed_as(false).abilities;
    let read_as = offered("ungranted");
    let mut draft = Abilities::new();
    draft.toggle(&list, MAIL_ADDRESS);
    draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, &"é".repeat(200));
    let text = draft.typed(&list, MAIL_ADDRESS, &read_as, ADDRESS).unwrap();
    assert_eq!(text, "é".repeat(127));
}

/// A saved address stands in the field once it is opened. Another one is a
/// change, and the saved one typed back, or the row folded, is none.
#[test]
fn a_saved_address_is_read_changed_and_undone_as_a_pick_is() {
    let list = listed_as(true).abilities;
    let read_as = offered("granted");
    let held = holding(read_as.clone());
    let read = read(&list, &held);
    let mut draft = Abilities::new();
    let shown = row_with(&read, &draft);
    assert_eq!(shown.reads.as_deref(), Some("Reads: billing@example.com"));
    assert_eq!((shown.lists, shown.source), (None, None));
    assert!(draft.open(&list, MAIL_ADDRESS));
    assert_eq!(field(&row_with(&read, &draft)).text, BILLING);
    assert_eq!(draft.pending(&read), AbilitySave::default());

    draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, "sales@example.com");
    let shown = row_with(&read, &draft);
    assert!(shown.changed);
    assert_eq!(
        shown.reads.as_deref(),
        Some("Reads: billing@example.com"),
        "what is saved, until Save"
    );
    assert_eq!(draft.pending(&read).changes, 1);
    draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, "");
    assert_eq!(field(&row_with(&read, &draft)).text, "");
    assert_eq!(
        draft.pending(&read).waiting.as_deref(),
        Some("Enter an email address first.")
    );
    draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, BILLING);
    assert_eq!(draft.pending(&read), AbilitySave::default());
    draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, "x@example.com");
    draft.open(&list, MAIL_ADDRESS);
    assert_eq!(draft.pending(&read), AbilitySave::default());
}

/// A refusal of the address stands under the field, names the Fonso this
/// app knows, and goes when the person types; the text stays. Any other
/// refusal stays on the row.
#[test]
fn a_refused_address_says_why_under_its_field_until_the_person_types() {
    let list = listed_as(false).abilities;
    let read_as = offered("ungranted");
    let held = holding(read_as.clone());
    let here = Read {
        fonsos: &Known,
        ..read(&list, &held)
    };
    let nameless = Read {
        computer: None,
        ..read(&list, &held)
    };
    let there = |name| Read {
        fonsos: &Known,
        ..paired(&list, &held, name, true)
    };
    let stranger = Refusal::AddressTaken(Some("someone-else".into()));
    for (refusal, read, words) in [
        (
            invalid(),
            &here,
            "Enter one email address, such as billing@example.com.",
        ),
        (
            taken(),
            &here,
            "Lin already gets the mail for this address.",
        ),
        (
            taken(),
            &there(Some("Studio")),
            "Lin already gets the mail for this address.",
        ),
        (
            stranger.clone(),
            &there(Some("Studio")),
            "Another Fonso on Studio already gets the mail for this address.",
        ),
        (
            stranger.clone(),
            &there(None),
            "Another Fonso on that computer already gets the mail for this address.",
        ),
        (
            Refusal::AddressTaken(None),
            &here,
            "Another Fonso on mac-garden already gets the mail for this address.",
        ),
        (
            stranger,
            &nameless,
            "Another Fonso on this computer already gets the mail for this address.",
        ),
    ] {
        let mut draft = Abilities::new();
        draft.toggle(&list, MAIL_ADDRESS);
        draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, BILLING);
        let changes = draft.changes(read);
        draft.start(&changes);
        draft.finish_after(&changes[0], Err(refusal), 0);
        let shown = row_with(read, &draft);
        assert_eq!(field(&shown).refused.as_deref(), Some(words));
        assert_eq!(field(&shown).text, BILLING);
        assert_eq!(shown.refused, None, "said once");
        draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, "b");
        assert_eq!(field(&row_with(read, &draft)).refused, None);
    }

    let mut draft = Abilities::new();
    draft.toggle(&list, MAIL_ADDRESS);
    draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, BILLING);
    let changes = draft.changes(&here);
    draft.start(&changes);
    draft.finish_after(&changes[0], Err(Refusal::Declined), 0);
    let shown = row_with(&here, &draft);
    assert_eq!(field(&shown).refused, None);
    assert!(shown.refused.is_some());
}

/// In a save of several the address's own row says why, and the others
/// keep what the person chose.
#[test]
fn a_refused_address_in_a_save_of_several_is_said_on_its_row_alone() {
    let mut list = listed_as(false).abilities;
    list[1] = super::list(false).remove(0);
    let read_as = offered("ungranted");
    let calendar = choices("ungranted");
    let mut held = holding(read_as.clone());
    held.insert(CALENDAR.to_owned(), ChoicesRead::Read(calendar.clone()));
    let read = Read {
        grant_items: listed_as(false).grant_items,
        fonsos: &Known,
        ..read(&list, &held)
    };
    let mut draft = Abilities::new();
    draft.toggle(&list, MAIL_ADDRESS);
    draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, BILLING);
    draft.toggle(&list, CALENDAR);
    draft.pick(&list, CALENDAR, &calendar, "calendar", WORK_1);
    let calls = draft.calls(&read).unwrap();
    let [AbilityCall::Grants(changes)] = calls.as_slice() else {
        panic!("one grant: {calls:?}")
    };
    draft.start(changes);
    draft.refuse_batch(changes, &taken(), &[MAIL_ADDRESS.to_owned()]);
    let shown = section(&read, &draft);
    assert_eq!(
        field(row_of(&shown, MAIL_ADDRESS)).refused.as_deref(),
        Some("Lin already gets the mail for this address.")
    );
    let calendar = row_of(&shown, CALENDAR);
    assert_eq!((calendar.check, &calendar.refused), (Check::On, &None));
    assert_eq!(draft.pending(&read).changes, 2, "nothing was saved");
}

/// Why nothing arrives: under what the row reads, and under the field
/// instead while that shows. It is said of the saved address only.
#[test]
fn a_closed_mail_is_said_under_the_saved_address() {
    let list = listed_as(true).abilities;
    let closed = holding(offered("not_running"));
    let mut barred = offered("not_running");
    barred.source_state = Some(crate::wire::ability_access::SourceState::NotPermitted);
    let barred = holding(barred);
    let draft = Abilities::new();
    let nameless = Read {
        computer: None,
        ..read(&list, &closed)
    };
    for (read, words) in [
        (
            paired(&list, &closed, Some("Studio"), true),
            "Mail isn\u{2019}t open on Studio. New mail arrives once it is.",
        ),
        (
            paired(&list, &closed, None, true),
            "Mail isn\u{2019}t open on that computer. New mail arrives once it is.",
        ),
        (
            nameless,
            "Mail isn\u{2019}t open on this computer. New mail arrives once it is.",
        ),
        (
            paired(&list, &barred, Some("Studio"), true),
            "Alfonso isn\u{2019}t allowed to control Mail on Studio, so new mail doesn\u{2019}t \
             arrive.",
        ),
    ] {
        assert_eq!(row_with(&read, &draft).source.as_deref(), Some(words));
        let mut opened = Abilities::new();
        opened.open(&list, MAIL_ADDRESS);
        let shown = row_with(&read, &opened);
        assert_eq!(field(&shown).source.as_deref(), Some(words));
        assert_eq!(shown.source, None, "said once");
    }
    let mut off = Abilities::new();
    off.toggle(&list, MAIL_ADDRESS);
    assert_eq!(row_with(&read(&list, &closed), &off).source, None);
}

/// A kind of text this app doesn't know has no field, and Save waits with
/// the same words.
#[test]
fn an_unknown_kind_has_no_field_and_asks_for_an_update() {
    let list = listed_as(false).abilities;
    let read_as = offered("unknown_kind");
    let held = holding(read_as.clone());
    let read = read(&list, &held);
    let mut draft = Abilities::new();
    draft.toggle(&list, MAIL_ADDRESS);
    let words = "Update Alfonso to change this.";
    let shown = row_with(&read, &draft);
    assert_eq!(shown.lists.unwrap()[0].entry, Some(Entry::Unknown(words)));
    assert!(!draft.enter(&list, MAIL_ADDRESS, &read_as, ADDRESS, BILLING));
    let pending = draft.pending(&read);
    assert_eq!(
        (pending.changes, pending.waiting.as_deref()),
        (0, Some(words))
    );
}
