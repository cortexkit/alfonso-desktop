//! What Messages may read, picked from the replies Browser and Computer Use
//! records in `fixtures/ability-access-pretag-b56a756c/management/messages`:
//! "All chats" or single people, never both, each person told apart by their
//! number or address.

use super::super::search::found;
use super::*;

const MESSAGES: &str = "@cortexkit/ability-messages";
const CHATS: &str = "conversation";
const ALL_CHATS: &str = "sfa7622bc7dca556607092fc1";
/// Two addresses of one contact, and two more people.
const ADA_NUMBER: &str = "s4ca360d7926e3798ebc36a35";
const ADA_ADDRESS: &str = "s2a37f680d1e795115855b2b4";
const OTHERS: [&str; 2] = ["sbed9b686bff86a087206dd79", "s792bf5797f3255a1f4c1462f"];

macro_rules! recorded_reply {
    ($name:literal) => {
        &include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../fixtures/ability-access-pretag-b56a756c/management/messages/",
            $name,
            ".reply.json"
        ))[..]
    };
}

fn messages(state: State) -> Vec<Ability> {
    vec![Ability {
        ability: MESSAGES.into(),
        title: "Messages".into(),
        state,
        unavailable: None,
        version: "1.0.0".into(),
        acts: false,
        changes: None,
        withdrawing: false,
        message: None,
    }]
}

/// Messages turned on over `choices`, before the person picks anything.
fn turned_on(list: &[Ability]) -> Abilities {
    let mut draft = Abilities::default();
    assert!(draft.toggle(list, MESSAGES));
    draft
}

fn sent(list: &[Ability], choices: &Choices, draft: &Abilities) -> Vec<Vec<u8>> {
    let held = BTreeMap::from([(MESSAGES.to_owned(), ChoicesRead::Read(choices.clone()))]);
    draft
        .changes(&read(list, &held))
        .iter()
        .map(|change| change.request("settings-agent").body())
        .collect()
}

#[test]
fn a_fresh_turn_on_starts_at_all_chats_and_sends_the_recorded_grant() {
    let list = messages(State::None);
    let choices = chosen(recorded_reply!("choices")).unwrap();
    let draft = turned_on(&list);
    assert_eq!(
        sent(&list, &choices, &draft),
        [recorded(fixture!(
            "ability-access-pretag-b56a756c/management/messages/grant.all.request.json"
        ))]
    );
}

/// Picking a person drops "All chats", so the pair the service refuses is
/// never sent; picking "All chats" drops every person.
#[test]
fn people_and_all_chats_are_never_sent_together() {
    let list = messages(State::None);
    let choices = chosen(recorded_reply!("choices")).unwrap();
    let mut draft = turned_on(&list);
    for id in [ADA_NUMBER, OTHERS[0], OTHERS[1]] {
        assert!(draft.pick(&list, MESSAGES, &choices, CHATS, id));
    }
    assert_eq!(
        sent(&list, &choices, &draft),
        [recorded(fixture!(
            "ability-access-pretag-b56a756c/management/messages/grant.people.request.json"
        ))]
    );
    assert!(draft.pick(&list, MESSAGES, &choices, CHATS, ALL_CHATS));
    assert_eq!(
        *draft.picked(&list[0], &choices),
        Selections::from([(CHATS.to_owned(), vec![ALL_CHATS.to_owned()])])
    );
    assert_eq!(
        chosen(recorded_reply!("exclusive_conflict")),
        Err(Refusal::Invalid)
    );
}

#[test]
fn two_people_of_one_name_differ_by_their_line_and_the_search_finds_it() {
    let list = messages(State::None);
    let choices = chosen(recorded_reply!("choices")).unwrap();
    let held = BTreeMap::from([(MESSAGES.to_owned(), ChoicesRead::Read(choices))]);
    let draft = turned_on(&list);
    let shown = section(&read(&list, &held), &draft);
    let chats = &rows(&shown)[0].lists.as_ref().unwrap()[0];
    assert_eq!(chats.options.len(), 301);
    let row = |id: &str| {
        let option = chats.options.iter().find(|option| option.id == id).unwrap();
        (option.label.as_str(), option.detail.as_deref())
    };
    assert_eq!(row(ADA_NUMBER), ("Ada Abbott", Some("+15550110000")));
    assert_eq!(
        row(ADA_ADDRESS),
        ("Ada Abbott", Some("ada.abbott@example.com"))
    );
    let all = found(chats, "");
    assert_eq!((all.alone.len(), all.shown.len()), (1, 300));
    assert_eq!(all.count.as_deref(), Some("All chats"));
    let one = found(chats, "ada.abbott@");
    let ids: Vec<&str> = one
        .shown
        .iter()
        .map(|&index| chats.options[index].id.as_str())
        .collect();
    assert_eq!(ids, [ADA_ADDRESS]);
}

/// A permission from an older build reads nothing now, and doesn't fall
/// back to "All chats".
#[test]
fn an_earlier_permission_picks_nothing_by_itself() {
    let list = messages(State::None);
    let choices = chosen(recorded_reply!("choices.earlier-grant")).unwrap();
    let mut draft = Abilities::default();
    assert!(draft.toggle(&list, MESSAGES));
    let picked = draft.picked(&list[0], &choices);
    assert!(picked.values().all(Vec::is_empty), "{picked:?}");
    assert!(sent(&list, &choices, &draft).is_empty());
    // A pick made on the older offer is refused as one no longer offered.
    assert_eq!(
        chosen(recorded_reply!("grant.earlier-offer")),
        Err(Refusal::NotOffered)
    );
}

/// Two saved numbers that no chat names any more still grant, so they are
/// listed and picked, and "All chats" is not.
#[test]
fn saved_numbers_without_a_chat_stay_listed_and_picked() {
    let list = messages(State::Granted);
    let choices = chosen(recorded_reply!("choices.saved-gone")).unwrap();
    let mut draft = Abilities::default();
    assert!(draft.show_lists(&list, MESSAGES));
    let picked = draft.picked(&list[0], &choices);
    let chats = &choices.sections[0];
    let named: Vec<_> = picked[&chats.key]
        .iter()
        .map(|id| {
            let option = chats.options.iter().find(|option| option.id == *id);
            let option = option.expect("a picked number is listed");
            (option.label.as_str(), option.detail.as_deref())
        })
        .collect();
    let line = Some("No matching contact");
    assert_eq!(named, [("+15550110000", line), ("+15550110001", line)]);
    // Nothing changed, so nothing is sent.
    assert!(sent(&list, &choices, &draft).is_empty());
}

/// The same service without the newer members still reads as a plain list.
#[test]
fn choices_without_the_newer_members_still_read() {
    let choices = chosen(recorded_reply!("choices.old-reader")).unwrap();
    let chats = &choices.sections[0];
    assert!(!chats.searchable && chats.exclusive.is_empty() && chats.default.is_empty());
    assert_eq!(chats.options.len(), 301);
}
