//! Approval cards from a paired computer, in the title bar's list and in
//! their dialog: sorted among this computer's, named with their computer
//! when a module asks, and declined only when that computer can't take an
//! Allow from here: the card says it needs the person's check, or the
//! computer refused one.

use serde_json::Value;

use super::*;
use crate::gate::Press;
use crate::model::Model;
use crate::panes::ask_dialog::answer::Armed;
use crate::panes::ask_dialog::approval::{
    self, Choices, Grants, HeldBack, Pick, approve_elsewhere,
    sheet::{self, Folds},
};
use crate::wire::consent::{self, Update};

const WORKSHOP: &str = "workshop-fingerprint";
const TEST_VM: &str = "Test VM";

fn basal_list() -> Value {
    serde_json::from_slice(fixture_bytes!(
        "basal-flow-install-cards-served-v1.2/phone-list-pending.json"
    ))
    .unwrap()
}

/// The paired-phone list Cingulate served for the flow runner's cards,
/// through the real reader, each id given `prefix`.
fn basal(prefix: &str) -> Vec<consent::Card> {
    let mut list = basal_list();
    for record in list["result"]["records"].as_array_mut().unwrap() {
        let id = record["elicitationId"].as_str().unwrap().to_owned();
        record["elicitationId"] = format!("{prefix}{id}").into();
    }
    consent::page(&serde_json::to_vec(&list).unwrap())
        .unwrap()
        .0
}

/// The served phone card an agent's pack asks for, which also needs the
/// person's check to allow.
fn agent_card() -> consent::Card {
    let cases: Value =
        serde_json::from_slice(fixture_bytes!("consent-card-picks-v1.1/cases.json")).unwrap();
    let pending = serde_json::to_vec(&cases["phone_pending"]["reply"]["body"]).unwrap();
    consent::page(&pending).unwrap().0.remove(0)
}

/// Only a module's name can include the paired computer. With an agent
/// as the asker the heading would look right even without the marker.
fn everywhere_card() -> consent::Card {
    let mut list = basal_list();
    let record = &mut list["result"]["records"][0];
    record["elicitationId"] = "e-el_1".into();
    record["appliesTo"] = "every_computer".into();
    consent::page(&serde_json::to_vec(&list).unwrap())
        .unwrap()
        .0
        .remove(0)
}

/// A model listing every card `approvals` holds, as the live model does.
fn model_of(approvals: &Approvals, now: i64) -> Model {
    let mut model = Model::sample(0);
    model.now = now;
    model.asks = approvals
        .cards
        .values()
        .map(crate::live::tests_approval)
        .collect();
    model
}

/// The name a row from `approvals` gives the card `id` lists, naming its
/// paired computer, when it has one, `Test VM`.
fn who(approvals: &Approvals, id: &str) -> String {
    let model = model_of(approvals, 0);
    let ask = model.asks.iter().find(|ask| ask.id == id).unwrap();
    let there = approvals.computer_of(id).map(|_| TEST_VM);
    let row = row(
        &model,
        approvals,
        Approval::Card(ask),
        crate::clock::Zone::Utc,
        there,
        &|_| 1,
        &|_| false,
    );
    row.who.into_owned()
}

#[test]
fn a_paired_computers_cards_sort_among_this_computers_soonest_first() {
    let created = basal("")[0].created_at;
    let at = |mut card: consent::Card, offset: i64, expires: Option<i64>| {
        card.created_at = created + offset;
        card.expires_at = expires.map(|after| created + after);
        card
    };
    let here = basal("h-");
    let there = basal("w-");
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(vec![
        at(here[0].clone(), 3_000, None),
        at(here[1].clone(), 0, Some(600_000)),
    ]));
    approvals.apply_there(
        WORKSHOP,
        Update::All(vec![
            at(there[0].clone(), 1_000, None),
            at(there[1].clone(), 0, Some(120_000)),
        ]),
    );
    let model = model_of(&approvals, created);
    let shown: Vec<Target> = ordered(&model, &[], None, false, &[])
        .into_iter()
        .map(Approval::target)
        .collect();
    let ask = |id: &str| Target::Ask(id.into());
    assert_eq!(
        shown,
        [ask("w-el_2"), ask("h-el_2"), ask("w-el_1"), ask("h-el_1")]
    );
}

#[test]
fn a_module_card_from_a_paired_computer_names_that_computer_in_the_list() {
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(basal("h-")[..1].to_vec()));
    let everywhere = everywhere_card();
    let mut agent = agent_card();
    agent.id = "a-el_1".into();
    approvals.apply_there(
        WORKSHOP,
        Update::All(vec![basal("w-").remove(0), everywhere, agent]),
    );
    assert_eq!(who(&approvals, "w-el_1"), "Automations on Test VM");
    assert_eq!(who(&approvals, "e-el_1"), "Automations");
    // This computer's card names no computer, and neither does a card whose
    // Allow changes every computer.
    for id in ["h-el_1", "e-el_1"] {
        let words = who(&approvals, id);
        assert!(!words.contains(TEST_VM), "{id}: {words}");
    }
    assert_eq!(who(&approvals, "a-el_1"), "ALF on Test VM");
}

/// The dialog's lead line for `card`, listed on the computer named
/// `computer` (none for this one).
fn asker(card: &consent::Card, computer: Option<&str>) -> String {
    let ask = crate::live::tests_approval(card);
    let folds = Folds::default();
    let vault = approval::grants::VaultChoices::at(&ask, 0);
    sheet::show(
        Some(card),
        &ask,
        None,
        sheet::State {
            now: 0,
            clock: Default::default(),
            folds: &folds,
            vault: &vault,
            vault_stop: None,
            hide_decline: false,
            armed: None,
            sending: None,
            can_act: true,
            danger_open: false,
            secret_field: false,
            notice: None,
            computer,
            connect_here: true,
            settings_here: false,
            picks: None,
            flow_keys: None,
            headline_lines: &|_| 1,
        },
    )
    .asker
}

#[test]
fn a_module_card_from_a_paired_computer_names_that_computer_in_its_dialog() {
    let card = basal("").remove(0);
    assert_eq!(asker(&card, Some(TEST_VM)), "Automations on Test VM asks");
    assert_eq!(asker(&card, None), "Automations asks");
    let everywhere = everywhere_card();
    assert_eq!(asker(&everywhere, Some(TEST_VM)), "Automations asks");
    assert_eq!(asker(&agent_card(), Some(TEST_VM)), "ALF on Test VM asks");
}

#[test]
fn a_cards_notification_names_who_asks_as_its_dialog_does() {
    use crate::notify::{Why, ask_words};
    let card = basal("w-").remove(0);
    let ask = crate::live::tests_approval(&card);
    let model = model_of(&Approvals::default(), 0);
    let (title, _) = ask_words(&ask, &Why::Asked, &model, Some(&card), Some(TEST_VM));
    assert_eq!(title, "Automations on Test VM asks for approval");
    let all = everywhere_card();
    let (title, _) = ask_words(
        &crate::live::tests_approval(&all),
        &Why::Asked,
        &model,
        Some(&all),
        Some(TEST_VM),
    );
    assert_eq!(title, "Automations asks for approval");
    assert_eq!(
        asker(&card, Some(TEST_VM)),
        "Automations on Test VM asks",
        "the dialog's head"
    );
    // Nothing named: never a stand-in such as "No Alfonso".
    let mut nameless = card;
    nameless.requester.clear();
    let ask = crate::live::tests_approval(&nameless);
    let (title, _) = ask_words(&ask, &Why::Asked, &model, Some(&nameless), None);
    assert_eq!(title, approval::NO_ASKER);
}

#[test]
fn a_paired_card_that_needs_the_persons_check_offers_only_decline_from_the_start() {
    let held = HeldBack::default();
    let check = agent_card();
    assert_eq!(check.require_presence, Some(true));
    assert!(approval::withholds_allow(&check, true, &held));
    // Here, Allow runs this computer's own check.
    assert!(!approval::withholds_allow(&check, false, &held));
    // A card that doesn't say is offered until its computer refuses.
    let unknown = basal("").remove(0);
    assert_eq!(unknown.require_presence, None);
    assert!(!approval::withholds_allow(&unknown, true, &held));
}

#[test]
fn a_refused_allow_is_not_offered_again_until_the_card_changes() {
    assert_eq!(
        approve_elsewhere(TEST_VM),
        "Approve this on your phone or on Test VM."
    );
    let card = basal("").remove(0);
    let mut held = HeldBack::default();
    assert!(!held.holds(&card));
    held.hold(card.clone());
    assert!(held.holds(&card), "the same card stays declined only");
    assert!(approval::withholds_allow(&card, true, &held));
    assert!(!approval::withholds_allow(&card, false, &held));
    let mut pending = std::collections::BTreeMap::from([(card.id.clone(), card.clone())]);
    assert!(!held.retain_pending(&pending));
    assert!(held.holds(&card));
    // The card changes (its requester refreshed it): Allow is offered again.
    let mut changed = card.clone();
    changed.round += 1;
    assert!(!held.holds(&changed));
    assert!(!approval::withholds_allow(&changed, true, &held));
    pending.insert(card.id.clone(), changed);
    assert!(held.retain_pending(&pending));
    assert!(held.is_empty());
}

#[test]
fn a_withheld_allow_takes_no_press_but_decline_still_does() {
    let ask = crate::live::tests_approval(&agent_card());
    let allow = ask.options.iter().position(|o| o.grant).unwrap();
    let decline = ask.options.iter().position(|o| !o.grant).unwrap();
    let shown = |grants| Choices {
        can_act: true,
        danger_open: false,
        hide_decline: false,
        armed: None,
        grants,
    };
    assert_eq!(
        approval::pick(&ask, allow, Press::Direct, shown(Grants::Withheld)),
        Pick::Nothing
    );
    assert_eq!(
        approval::pick(&ask, allow, Press::Direct, shown(Grants::OrdinaryOnly)),
        Pick::Ready
    );
    assert_eq!(
        approval::pick(&ask, decline, Press::Direct, shown(Grants::Withheld)),
        Pick::Ready
    );
    let armed = Choices {
        armed: Some(Armed::Option(decline)),
        ..shown(Grants::Withheld)
    };
    assert_eq!(
        approval::pick(&ask, decline, Press::Direct, armed),
        Pick::Answer
    );
}

/// The row's question is the card's headline, as its dialog shows it, and a
/// card only the phone can answer says so in place of the time left.
#[test]
fn a_row_shows_the_cards_headline_and_where_to_answer_a_phone_only_card() {
    let mut card = basal("").remove(0);
    card.prompt = "basal disabled host-flow: it reached its limit of 1 call per 60-second window in 1 window in a row.".into();
    card.expires_at = Some(600_000);
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(vec![card.clone()]));
    let model = model_of(&approvals, 0);
    let ask = model.asks.iter().find(|ask| ask.id == card.id).unwrap();
    let shown = |lines: &dyn Fn(&str) -> usize| {
        let row = row(
            &model,
            &approvals,
            Approval::Card(ask),
            crate::clock::Zone::Utc,
            None,
            lines,
            &|_| false,
        );
        (
            row.byline(),
            row.question.into_owned(),
            row.time.map(|time| time.words),
        )
    };
    let (byline, question, time) = shown(&|_| 3);
    assert_eq!(question, card.title, "a long prompt gives way to the title");
    assert_eq!(byline, "Automations", "the kind isn't said twice");
    assert!(
        time.is_some_and(|time| time != approval::ON_YOUR_PHONE_ROW),
        "an ordinary card shows its time left"
    );
    let (byline, question, _) = shown(&|_| 2);
    assert_eq!(question, card.prompt);
    assert_eq!(byline, format!("Automations \u{b7} {}", card.title));

    let mut plan = card.clone();
    plan.kind = "config_plan".into();
    approvals.apply(Update::All(vec![plan]));
    let row = row(
        &model,
        &approvals,
        Approval::Card(ask),
        crate::clock::Zone::Utc,
        None,
        &|_| 1,
        &|_| false,
    );
    assert_eq!(
        row.time.map(|time| time.words).as_deref(),
        Some(approval::ON_YOUR_PHONE_ROW)
    );
}

/// A command card's row asks the question its dialog always asks, not the
/// card's prompt, which the dialog shows as the warning under it.
#[test]
fn a_command_cards_row_asks_its_dialogs_question() {
    let cases: Value =
        serde_json::from_slice(fixture_bytes!("sandbox-escape-v1/cases.json")).unwrap();
    let card = consent::card(&cases["desktop-get"]["reply"]["result"]).unwrap();
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(vec![card.clone()]));
    let model = model_of(&approvals, card.created_at);
    let ask = model.asks.iter().find(|ask| ask.id == card.id).unwrap();
    let row = row(
        &model,
        &approvals,
        Approval::Card(ask),
        crate::clock::Zone::Utc,
        None,
        &|_| 1,
        &|_| false,
    );
    assert_eq!(row.question, consent::sandbox_escape::TITLE);
}

/// A card's row in the list as its reply is served: the words in place of
/// the time left, and what it says the card is about.
fn row_of(reply: &serde_json::Value) -> (Option<String>, Option<String>) {
    let card = crate::wire::consent::card_from_bytes(&serde_json::to_vec(reply).unwrap()).unwrap();
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(vec![card.clone()]));
    let model = model_of(&approvals, 1_800_000_001_000);
    let ask = model.asks.iter().find(|ask| ask.id == card.id).unwrap();
    let row = row(
        &model,
        &approvals,
        Approval::Card(ask),
        crate::clock::Zone::Utc,
        None,
        &|_| 1,
        &|_| false,
    );
    (row.time.map(|time| time.words), row.about)
}

#[test]
fn a_card_with_several_records_counts_every_row_and_a_kind_not_answered_here_names_the_phone() {
    let suite: serde_json::Value =
        serde_json::from_str(fixture!("grant-card-batch-v1.1/cases.json")).unwrap();
    let reply = &suite["approved"]["get"]["reply"];
    let (time, about) = row_of(reply);
    assert_eq!(about.as_deref(), Some("5 permissions"));
    assert!(time.is_some_and(|time| time != approval::ON_YOUR_PHONE_ROW));

    let mut one = reply.clone();
    one["result"]["grant"] = one["result"]["grant"]["records"][0].take();
    let (time, _) = row_of(&one);
    assert!(time.is_some_and(|time| time != approval::ON_YOUR_PHONE_ROW));

    // The same secret given anew rather than kept.
    let suite: serde_json::Value =
        serde_json::from_str(fixture!("grant-card-secrets-v1.2/cases.json")).unwrap();
    let new = &suite["cases"][0]["get"]["reply"];
    let (time, about) = row_of(new);
    assert_eq!(time.as_deref(), Some(approval::ON_YOUR_PHONE_ROW));
    assert!(about.is_some(), "its rows can still be read");
}

/// A saved login's request reads the same in the list, in its notification
/// and in its dialog, and its row doesn't ask a second question beside it.
#[test]
fn a_saved_logins_row_and_notification_ask_what_its_dialog_asks() {
    let suite: serde_json::Value =
        serde_json::from_str(fixture!("grant-card-secrets-v1.2/cases.json")).unwrap();
    let cases = suite["cases"].as_array().unwrap();
    for (name, question) in [
        (
            "flow-site-login",
            "Sign in to accounts.example.com with the saved login \u{201c}site-password\u{201d}?",
        ),
        ("flow-api-key", "Allow this access?"),
    ] {
        let case = cases.iter().find(|case| case["case"] == name).unwrap();
        let reply = serde_json::to_vec(&case["get"]["reply"]).unwrap();
        let card = consent::card_from_bytes(&reply).unwrap();
        let mut approvals = Approvals::default();
        approvals.apply(Update::All(vec![card.clone()]));
        let model = model_of(&approvals, 1_800_000_001_000);
        let ask = model.asks.iter().find(|ask| ask.id == card.id).unwrap();
        assert_eq!(ask.q, question);
        let row = row(
            &model,
            &approvals,
            Approval::Card(ask),
            crate::clock::Zone::Utc,
            None,
            &|_| 1,
            &|_| false,
        );
        assert_eq!(row.question, question);
        assert_eq!(row.byline(), "Credential Vault");
        assert_eq!(headline(&card, |_| 1).headline, question);
    }
}
