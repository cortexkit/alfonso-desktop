//! A section that takes one typed email address: the service's recordings in
//! `fixtures/mail-address-v1-pretag`, and samples made up for what they don't
//! show, in `fixtures/ability-mail-address-made-up`.

use crate::wire::card_picks::{Input, InputKind, Selections, meets, selections};

use super::*;

const MAIL_ADDRESS: &str = "@cortexkit/ability-mail-address";
const BILLING: &str = "billing@example.com";

fn made_up(name: &str) -> &'static str {
    match name {
        "list.none" => fixture!("ability-mail-address-made-up/list.none.json"),
        "ungranted" => fixture!("ability-mail-address-made-up/choices.ungranted.json"),
        "granted" => fixture!("ability-mail-address-made-up/choices.granted.json"),
        "not_running" => fixture!("ability-mail-address-made-up/choices.not_running.json"),
        "unknown_kind" => fixture!("ability-mail-address-made-up/choices.unknown_kind.json"),
        "address_invalid" => fixture!("ability-mail-address-made-up/address_invalid.json"),
        "address_taken" => fixture!("ability-mail-address-made-up/address_taken.json"),
        "items.address_taken" => {
            fixture!("ability-mail-address-made-up/items.address_taken.json")
        }
        other => panic!("no made-up sample {other}"),
    }
}

fn read(name: &str) -> Choices {
    chosen(made_up(name).as_bytes()).unwrap()
}

/// The sample `name` with `edit` made on its result.
fn with(name: &str, edit: impl Fn(&mut Value)) -> Result<Choices, Refusal> {
    let mut reply: Value = serde_json::from_str(made_up(name)).unwrap();
    edit(&mut reply["result"]);
    chosen(reply.to_string().as_bytes())
}

fn typed(text: &str) -> Selections {
    Selections::from([("address".to_owned(), vec![text.to_owned()])])
}

#[test]
fn a_typed_section_says_its_kind_its_limit_and_its_hint() {
    let ungranted = read("ungranted");
    assert_eq!(ungranted.picks, None);
    let section = &ungranted.sections[0];
    assert_eq!(section.label, "Email address");
    assert_eq!(
        section.input,
        Some(Input {
            kind: InputKind::Email,
            max_bytes: Some(254),
            hint: Some("The Fonso gets mail to this address when it arrives in Mail.".into()),
        })
    );
    assert_eq!(
        read("unknown_kind").sections[0]
            .input
            .as_ref()
            .unwrap()
            .kind,
        InputKind::Other
    );
    // Anything but a known kind is one this app doesn't know, never a list
    // with nothing in it.
    for input in [json!({}), json!({"kind": 3}), json!("email"), json!([])] {
        let read = with("ungranted", |reply| {
            reply["sections"][0]["input"] = input.clone();
        });
        let kind = read.unwrap().sections[0].input.as_ref().unwrap().kind;
        assert_eq!(kind, InputKind::Other, "{input}");
    }
    // The pinned lists to pick from have no such member.
    let calendar = chosen(sample("choices.ungranted").as_bytes()).unwrap();
    assert_eq!(calendar.sections[0].input, None);
}

/// The saved picks hold the text itself, whatever the options say, and a
/// grant sends it back in both forms.
#[test]
fn the_picks_hold_the_text_itself_both_ways() {
    let granted = read("granted");
    assert_eq!(granted.picks, Some(typed(BILLING)));
    let without_options = with("granted", |reply| {
        reply["sections"][0]["options"] = json!([]);
    });
    assert_eq!(without_options.unwrap().picks, Some(typed(BILLING)));
    assert!(
        with("granted", |reply| {
            reply["picks"]["address"] = json!([BILLING, "sales@example.com"]);
        })
        .is_err(),
        "more texts than the section takes"
    );

    let digest = granted.reach_digest.as_str();
    let picks = typed(BILLING);
    let item = GrantItem {
        ability: MAIL_ADDRESS,
        picks: &picks,
        reach_digest: digest,
        changes: None,
    };
    let single = grant("agent-1", item);
    let body: Value = serde_json::from_slice(&single.body()).unwrap();
    assert_eq!(
        body["params"],
        json!({
            "ability": MAIL_ADDRESS,
            "agent_id": "agent-1",
            "picks": {"address": [BILLING]},
            "reach_digest": digest,
        })
    );
    let items = super::super::grant_items("agent-1", &[item]);
    let body: Value = serde_json::from_slice(&items.body()).unwrap();
    assert_eq!(
        body["params"]["items"],
        json!([{
            "ability": MAIL_ADDRESS,
            "picks": {"address": [BILLING]},
            "reach_digest": digest,
        }])
    );
}

/// White space at both ends goes; the rest is sent as typed, and nothing
/// but white space is no text. A kind this app doesn't know goes back
/// exactly as it was read.
#[test]
fn what_is_sent_is_the_text_without_the_white_space_around_it() {
    let sections = read("ungranted").sections;
    for (text, sent) in [
        (
            " \tBilling+Test@Example.com \u{a0}",
            "Billing+Test@Example.com",
        ),
        ("not an address", "not an address"),
    ] {
        let picks = selections(&sections, &typed(text));
        assert_eq!(picks, typed(sent));
        assert!(meets(&sections, &picks));
    }
    let empty = selections(&sections, &typed(" \u{2003} "));
    assert_eq!(empty["address"], Vec::<String>::new());
    assert!(!meets(&sections, &empty));
    let unknown = read("unknown_kind").sections;
    assert_eq!(selections(&unknown, &typed(" 12 ")), typed(" 12 "));
}

#[test]
fn a_text_is_cut_at_the_limit_in_bytes_and_never_inside_a_character() {
    let mut input = read("ungranted").sections.remove(0).input.unwrap();
    input.max_bytes = Some(4);
    assert_eq!(input.fitting("abcd"), "abcd");
    assert_eq!(input.fitting("abcde"), "abcd");
    assert_eq!(input.fitting("abc\u{e9}"), "abc", "é takes two bytes");
    assert_eq!(input.fitting("ab\u{e9}x"), "ab\u{e9}");
    input.max_bytes = None;
    assert_eq!(input.fitting("abcde"), "abcde");
}

#[test]
fn the_choices_say_why_nothing_arrives_only_for_reasons_this_app_knows() {
    assert_eq!(read("granted").source_state, None);
    assert_eq!(
        read("not_running").source_state,
        Some(SourceState::NotRunning)
    );
    for (said, state) in [
        (
            json!({"reason": "not_permitted"}),
            Some(SourceState::NotPermitted),
        ),
        (json!({"reason": "a_newer_reason"}), None),
        (json!({}), None),
        (json!(null), None),
        (json!("not_running"), None),
    ] {
        let read = with("granted", |reply| reply["source_state"] = said.clone());
        assert_eq!(read.unwrap().source_state, state, "{said}");
    }
}

/// Both refusals of an address, for one ability alone and in a grant of
/// several, where the refusal may name the ability with or without the
/// list of every ability refused.
#[test]
fn an_address_is_refused_alone_and_in_a_grant_of_several() {
    let alone = |name: &str| switched(Op::AbilityAccessGrant, made_up(name).as_bytes());
    let taken = Refusal::AddressTaken(Some("lin-agent".into()));
    assert_eq!(alone("address_invalid"), Err(Refusal::AddressInvalid));
    assert_eq!(alone("address_taken"), Err(taken.clone()));
    assert_eq!(
        switched(Op::AbilityAccessGrant, br#"{"outcome":"address_taken"}"#),
        Err(Refusal::AddressTaken(None))
    );
    let asked = ["@cortexkit/ability-contacts", MAIL_ADDRESS];
    let mut several: Value = serde_json::from_str(made_up("items.address_taken")).unwrap();
    let refused = |reason: Refusal| GrantResult::Refused {
        reason,
        abilities: vec![MAIL_ADDRESS.to_owned()],
    };
    assert_eq!(
        granted_items(&asked, several.to_string().as_bytes()),
        refused(taken.clone())
    );
    several["detail"]
        .as_object_mut()
        .unwrap()
        .remove("abilities");
    assert_eq!(
        granted_items(&asked, several.to_string().as_bytes()),
        refused(taken)
    );
    let invalid = json!({
        "outcome": "invalid_request",
        "detail": {"reason": "address_invalid", "ability": MAIL_ADDRESS},
    });
    assert_eq!(
        granted_items(&asked, invalid.to_string().as_bytes()),
        refused(Refusal::AddressInvalid)
    );
}

/// The service's own recordings: the field with its limit, the saved address,
/// both reasons why nothing arrives, and both refusals.
#[test]
fn the_services_recordings_read_as_the_page_needs_them() {
    let choices = |body: &str| chosen(body.as_bytes()).unwrap();
    let new = choices(fixture!(
        "mail-address-v1-pretag/choices.no-address.reply.json"
    ));
    assert_eq!(new.picks, None);
    let input = new.sections[0].input.as_ref().unwrap();
    assert_eq!((input.kind, input.max_bytes), (InputKind::Email, Some(100)));
    let saved = Some(typed("mira.billing@example.com"));
    for (body, state) in [
        (
            fixture!("mail-address-v1-pretag/choices.saved.reply.json"),
            None,
        ),
        (
            fixture!("mail-address-v1-pretag/choices.not-running.reply.json"),
            Some(SourceState::NotRunning),
        ),
        (
            fixture!("mail-address-v1-pretag/choices.not-permitted.reply.json"),
            Some(SourceState::NotPermitted),
        ),
    ] {
        let read = choices(body);
        assert_eq!((read.picks, read.source_state), (saved.clone(), state));
    }

    let alone = |body: &str| switched(Op::AbilityAccessGrant, body.as_bytes());
    let taken = || Refusal::AddressTaken(Some("fonso-lin".into()));
    assert_eq!(
        alone(fixture!(
            "mail-address-v1-pretag/address-invalid.reply.json"
        )),
        Err(Refusal::AddressInvalid)
    );
    assert_eq!(
        alone(fixture!("mail-address-v1-pretag/address-taken.reply.json")),
        Err(taken())
    );
    assert_eq!(
        granted_items(
            &["@cortexkit/ability-calendar", MAIL_ADDRESS],
            fixture!("mail-address-v1-pretag/address-taken.items.reply.json").as_bytes()
        ),
        GrantResult::Refused {
            reason: taken(),
            abilities: vec![MAIL_ADDRESS.to_owned()],
        }
    );
    let list = listing(fixture!("mail-address-v1-pretag/list.reply.json").as_bytes()).unwrap();
    assert!(list.abilities.iter().any(|one| one.ability == MAIL_ADDRESS));
}
