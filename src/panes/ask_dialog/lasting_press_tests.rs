//! An everyday permission that two presses give, and the first one, whose
//! check sets that up, over Approvals' recorded cards. The keys lie in stores
//! in memory and the services are played, so what Touch ID, Windows Hello or
//! a real vault does isn't shown here.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_approval_key::{CheckOutcome, GuardKind};
use alfonso_core::panes::approval_key::DECLINED_APPROVAL;
use alfonso_core::panes::computer_check;
use alfonso_core::panes::lasting::{CHECK_NOW, PRESS_ENOUGH};
use alfonso_core::permission_sign::samples::cards::{edit, served, tapped};
use alfonso_core::wire::Link;
use alfonso_core::wire::consent::PRESENCE_REQUIRED;
use serde_json::{Value, json};

use super::lasting_sign_tests::{EPOCH, Page, page, page_asking};
use super::picks_scenes;
use crate::screen_tests::settle;
use crate::source::approval_key::second_key::played::Services;
use crate::source::screen_reader::{Recorder, played};

const CREATE: &str = "approver.tap_key_create";
const SIGN: &str = "approver.tap_sign";
const REGISTER: &str = "callosum.local_tap_key_register";

/// The card "Always allow emails to anna@example.com" for which a press is
/// enough, as the service lists it under `id`.
fn everyday(id: &str) -> Value {
    let mut card = served(&tapped("option"));
    card["elicitationId"] = json!(id);
    card
}

/// `page`, on a computer whose services keep and register a second key.
fn with_services(mut page: Page) -> (Page, Arc<Services>) {
    let first = page.rt.state.lasting_key(None).expect("the approval key");
    let first = hex::encode(first.approval_key().fingerprint());
    let services = Services::new(first, EPOCH);
    let own = services.clone();
    page.rt.update(move |s, _| {
        local_setting(s, json!("tap"));
        s.test_second_key(&own);
    });
    settle(&mut page.rt, 3);
    let read = ["approver.tap_key_status", "callosum.local_tap_key_status"];
    assert_eq!(services.asked(), read, "it is only read by itself");
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
    (page, services)
}

fn local_setting(s: &mut crate::state::App, value: Value) {
    s.data
        .approval_keys
        .shared_description(Some((EPOCH, "10000000000000000000000000000000".into())));
    crate::source::settings_reads::Driver::test_effective_user_setting(
        &mut s.data,
        super::card_check_key(),
        json!({"card_check": value}),
    );
}

fn first_time(outcome: CheckOutcome) -> (Page, Arc<Services>) {
    with_services(page(&everyday("el_1"), outcome, true))
}

fn follow(page: &mut Page) {
    page.rt.update(|s, _| s.test_follow_second_key());
    settle(&mut page.rt, 3);
}

/// A computer that is set up, with a new card open.
fn set_up() -> (Page, Arc<Services>) {
    let (mut page, services) = first_time(CheckOutcome::Approved);
    page.digit("2");
    page.check();
    follow(&mut page);
    services.asked();
    open(&mut page, &everyday("el_2"));
    assert_eq!((page.checks(), page.params().len()), (1, 1));
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
    (page, services)
}

fn open(page: &mut Page, card: &Value) {
    let card = card.clone();
    page.rt.update(move |s, tx| {
        crate::dialog::close(s, tx);
        picks_scenes::install(s, &card);
    });
    settle(&mut page.rt, 3);
}

/// Whether the lasting answer says that it asks for the check.
fn asks(page: &Page, row: usize) -> bool {
    let spoken = page.answer(row).label.unwrap_or_default();
    spoken.contains(&computer_check::badge_spoken(computer_check::badge()))
}

fn offers(page: &Page) -> bool {
    let drawn = page.rt.elements().into_iter();
    let mut texts = drawn.filter_map(|e| e.text);
    texts.any(|text| text.ends_with(PRESS_ENOUGH))
}

fn signer(params: &Value) -> &str {
    params["grantSignatures"][0]["signer"].as_str().unwrap()
}

fn kinds() -> Vec<&'static str> {
    let passed = crate::gate::take_authorized();
    passed.into_iter().map(|one| one.kind).collect()
}

fn readied(page: &Page, row: usize) -> bool {
    crate::screen_tests::rect_of(&page.rt, &format!("option-{row}-tag")).is_some()
}

#[test]
fn the_first_permission_asks_once_and_the_next_needs_two_presses() {
    let (mut page, services) = first_time(CheckOutcome::Approved);
    assert!(asks(&page, 2) && offers(&page), "the row says both");
    page.digit("2");
    assert_eq!(kinds(), ["lasting_card.allow"]);
    assert_eq!(page.check(), 1);
    assert_eq!(page.checks(), 1, "one question for both");
    assert_eq!(services.asked(), [CREATE]);
    assert_eq!(page.params().len(), 1);
    assert_ne!(signer(&page.params()[0]), services.fingerprint());
    follow(&mut page);
    assert_eq!(services.asked(), [REGISTER], "registered after the answer");

    open(&mut page, &everyday("el_2"));
    assert!(!asks(&page, 2) && !offers(&page), "no computer check now");
    page.digit("2");
    assert!(readied(&page, 2) && kinds().is_empty());
    assert_eq!(page.check(), 0, "the first press does not sign");
    assert_eq!(page.params().len(), 1, "the first press does not answer");
    assert!(services.asked().is_empty(), "the first press makes no call");
    page.click("option-2");
    assert_eq!(kinds(), ["lasting_card.press"]);
    assert!(
        !page.answer(1).focusable,
        "nothing else answers it meanwhile"
    );
    assert_eq!(page.check(), 1);
    assert_eq!(page.checks(), 1, "nobody was asked again");
    assert_eq!(services.asked(), [SIGN]);
    let sent = page.params();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[1]["elicitationId"], "el_2");
    assert_eq!(signer(&sent[1]), services.fingerprint());
    assert!(sent[1].get("presence").is_none());
    // It is on its way, and no other press sends anything.
    page.digit("2");
    assert_eq!((page.check(), page.params().len()), (0, 2));
}

/// Windows Hello asks at every signature: the permission is asked about and
/// sent first, and a no to the second question changes nothing about it.
#[test]
fn a_system_that_asks_each_time_asks_about_the_permission_first() {
    let asks_each = GuardKind::WindowsHello;
    let hello = |second: CheckOutcome| {
        let card = everyday("el_1");
        let page = page_asking(&card, CheckOutcome::Approved, true, asks_each);
        let (mut page, services) = with_services(page);
        let questions = Arc::new(AtomicUsize::new(0));
        let count = questions.clone();
        page.rt.update(move |s, _| {
            s.data.approval_keys.store.check_in_memory = Some(Arc::new(move |_| {
                match count.fetch_add(1, Ordering::Relaxed) {
                    0 => CheckOutcome::Approved,
                    _ => second,
                }
            }));
        });
        page.digit("2");
        assert_eq!(page.check(), 1);
        assert_eq!(questions.load(Ordering::Relaxed), 1);
        assert_eq!(page.params().len(), 1, "sent before the second question");
        let mut asked = 0;
        page.rt.update(|s, _| asked = s.test_second_signs());
        assert_eq!((asked, questions.load(Ordering::Relaxed)), (1, 2));
        follow(&mut page);
        assert_eq!(page.params().len(), 1);
        services.asked()
    };
    assert_eq!(hello(CheckOutcome::Approved), [CREATE, REGISTER]);
    assert_eq!(hello(CheckOutcome::CancelledOrDeclined), [CREATE]);
}

#[test]
fn a_vault_that_makes_no_second_key_costs_nothing_and_isnt_asked_again_soon() {
    for reply in [
        json!({"result": {"error": {"class": "permanent", "code": "not_found"}}}),
        json!({"result": {"state": "none"}}),
        json!("nothing one can read"),
    ] {
        let (mut page, services) = first_time(CheckOutcome::Approved);
        services.answers(CREATE, reply);
        page.digit("2");
        assert_eq!(page.check(), 1);
        assert_eq!((page.checks(), page.params().len()), (1, 1));
        follow(&mut page);
        assert_eq!(services.asked(), [CREATE], "nothing is registered");
        open(&mut page, &everyday("el_2"));
        assert!(asks(&page, 2) && !offers(&page), "as before it");
        page.digit("2");
        page.check();
        assert_eq!((page.checks(), page.params().len()), (2, 2));
        assert_eq!(services.asked(), [""; 0]);
    }
}

/// A computer without a key store of its own, whose vault keeps both keys.
fn vaults_page() -> (Page, Arc<Services>) {
    let mut page = page(&everyday("el_1"), CheckOutcome::Unavailable, true);
    let (services, public) = Services::keeping_both(EPOCH);
    let own = services.clone();
    page.rt.update(move |s, _| {
        local_setting(s, json!("tap"));
        s.test_vaults_page_key(&public);
        s.test_second_key(&own);
    });
    settle(&mut page.rt, 3);
    services.asked();
    (page, services)
}

/// The vault asks one question for both signatures. One from before the
/// second key refuses the statement unasked, and then asks its one question
/// for the permission alone. After a no it isn't asked again.
#[test]
fn a_vault_that_keeps_the_approval_key_asks_once_too() {
    const BOTH: &str = "approver.sign";
    let press = |page: &mut Page, services: &Services| {
        assert!(asks(page, 2) && offers(page));
        page.digit("2");
        page.check();
        follow(page);
        assert_eq!(services.questions(), 1);
        assert_eq!(page.checks(), 0, "the computer itself asks nothing");
        services.asked()
    };
    let (mut page, services) = vaults_page();
    assert_eq!(press(&mut page, &services), [CREATE, BOTH, REGISTER]);
    assert_eq!(page.params().len(), 1);
    open(&mut page, &everyday("el_2"));
    assert!(!asks(&page, 2), "the press is enough now");

    let (mut page, services) = vaults_page();
    services.older.store(true, Ordering::Relaxed);
    assert_eq!(press(&mut page, &services), [CREATE, BOTH, BOTH]);
    assert_eq!(page.params().len(), 1, "signed and sent without it");

    let (mut page, services) = vaults_page();
    services.refuses(BOTH, "operator_declined");
    assert_eq!(press(&mut page, &services), [CREATE, BOTH]);
    assert!(page.params().is_empty());
}

#[test]
fn a_no_to_the_one_question_gives_neither() {
    let (mut page, services) = first_time(CheckOutcome::CancelledOrDeclined);
    page.digit("2");
    page.check();
    follow(&mut page);
    assert!(page.says(DECLINED_APPROVAL) && page.params().is_empty());
    assert_eq!(services.asked(), [CREATE]);
    assert!(
        asks(&page, 2) && !offers(&page),
        "not offered again so soon"
    );
}

/// Approvals wants the check after all: the card stays and says so, and only
/// another press goes on, with the check.
#[test]
fn a_press_that_isnt_enough_after_all_is_made_again_with_the_check() {
    let (mut page, services) = set_up();
    let refused = Err(PRESENCE_REQUIRED.to_owned());
    page.replies.borrow_mut().push_back(refused);
    page.digit("2");
    page.digit("2");
    page.check();
    settle(&mut page.rt, 3);
    assert_eq!((page.checks(), page.params().len()), (1, 2));
    assert!(page.says(CHECK_NOW));
    assert!(asks(&page, 2) && !offers(&page));
    assert_eq!(services.asked(), [SIGN], "nothing goes on by itself");
    page.digit("2");
    page.check();
    assert_eq!((page.checks(), page.params().len()), (2, 3));
    assert_ne!(signer(&page.params()[2]), services.fingerprint());
    assert_eq!(services.asked(), [""; 0]);
}

/// The vault has the last word on what the second key signs.
#[test]
fn what_the_vault_doesnt_sign_after_a_press_asks_for_the_check() {
    for code in ["not_everyday", "approver_key_missing", "text_not_signable"] {
        let (mut page, services) = set_up();
        services.refuses(SIGN, code);
        page.digit("2");
        page.digit("2");
        page.check();
        assert_eq!(page.params().len(), 1, "{code}: nothing was sent");
        assert!(page.says(CHECK_NOW), "{code}");
        assert!(asks(&page, 2), "{code}");
        page.digit("2");
        page.check();
        assert_eq!((page.checks(), page.params().len()), (2, 2), "{code}");
    }
}

/// The list says that the setting is stricter now, before the press or while
/// the vault signs.
#[test]
fn a_card_that_changes_meanwhile_signs_and_sends_nothing() {
    let (mut page, services) = set_up();
    let mut stricter = everyday("el_2");
    stricter["options"][1]["grant"]["signing"] = json!("check");
    page.digit("2");
    assert!(readied(&page, 2));
    page.relist(&stricter);
    assert_eq!(page.check(), 0);
    assert_eq!(page.params().len(), 1);
    assert!(!readied(&page, 2));
    assert!(asks(&page, 2), "the row says what the list says");
    assert!(services.asked().is_empty());
    page.digit("2");
    page.check();
    assert_eq!((page.checks(), page.params().len()), (2, 2));
    assert_eq!(services.asked(), [""; 0], "the first key signed");
}

#[test]
fn a_new_round_revision_or_computer_list_lets_go_of_the_first_press() {
    let changes: [fn(&mut Value); 3] = [
        |card| card["round"] = json!(1),
        |card| card["options"][1]["detail"] = json!("A different description"),
        |card| {
            edit(card, 1, |payload, card, record| {
                let one = json!(["10000000000000000000000000000000"]);
                payload["computers"] = one.clone();
                record["computers"] = one;
                card["computers"].as_array_mut().unwrap().truncate(1);
            })
        },
    ];
    for change in changes {
        let (mut page, services) = set_up();
        page.digit("2");
        assert!(readied(&page, 2));
        let mut card = everyday("el_2");
        change(&mut card);
        page.relist(&card);
        assert!(!readied(&page, 2));
        assert!(!asks(&page, 2));
        page.digit("2");
        assert!(readied(&page, 2));
        assert_eq!((page.check(), page.params().len()), (0, 1));
        assert!(services.asked().is_empty());
    }
}

#[test]
fn losing_the_connection_lets_go_of_the_first_press() {
    let (mut page, services) = set_up();
    page.digit("2");
    assert!(readied(&page, 2));
    page.rt
        .update(|s, _| s.data.sign_ins_transport_epoch = None);
    settle(&mut page.rt, 3);
    assert!(!readied(&page, 2));
    page.rt
        .update(|s, _| s.data.sign_ins_transport_epoch = Some(EPOCH));
    settle(&mut page.rt, 3);
    page.digit("2");
    assert!(readied(&page, 2));
    assert_eq!((page.check(), page.params().len()), (0, 1));
    assert!(services.asked().is_empty());
}

#[test]
fn a_lasting_permission_for_here_checks_if_the_effective_setting_is_stricter_or_unreadable() {
    for setting in [json!("tap_and_check"), json!(null)] {
        let (mut page, services) = set_up();
        page.digit("2");
        assert!(readied(&page, 2));
        page.rt.update(|s, _| local_setting(s, setting));
        settle(&mut page.rt, 3);
        assert!(asks(&page, 2));
        assert!(!readied(&page, 2));
        page.digit("2");
        assert_eq!(page.check(), 1);
        assert_eq!((page.checks(), page.params().len()), (2, 2));
        assert!(services.asked().is_empty());
    }
}

/// The card of an installation with two lists, each tick of which gives an
/// everyday permission.
#[test]
fn one_tick_needs_two_presses_and_two_need_the_check() {
    let case = tapped("sections_with_two_everyday");
    let mut card = case["answer"]["reply"]["result"]["elicitation"].clone();
    card["state"] = json!("pending");
    card["signatureList"] = json!(true);
    card["elicitationId"] = json!("el_3");
    let grants = case["picked_grants"]["reply"]["result"]["grants"].clone();
    let reply = |grants: &[&Value]| json!({"result": {"grants": grants, "picksDigest": "picks-1"}});

    let (mut page, services) = set_up();
    open(&mut page, &card);
    page.click("approval-pick-gmail-cedar");
    page.prepared(Ok(&reply(&[&grants[0]])));
    assert!(!asks(&page, 1), "one permission");
    page.digit("1");
    assert!(readied(&page, 1));
    page.click("approval-pick-chat-cedar");
    page.prepared(Ok(&reply(&[&grants[0], &grants[1]])));
    assert!(asks(&page, 1) && !offers(&page), "two of them");
    assert!(!readied(&page, 1));
    page.click("approval-pick-chat-cedar");
    page.prepared(Ok(&reply(&[&grants[0]])));
    assert!(!asks(&page, 1));
    page.digit("1");
    assert_eq!(page.check(), 0);
    assert_eq!(page.params().len(), 1);
    assert!(services.asked().is_empty());
    page.digit("1");
    page.check();
    assert_eq!((page.checks(), page.params().len()), (1, 2));
    assert_eq!(services.asked(), [SIGN]);
}

/// A press that isn't the person's own is asked about by the computer first,
/// since nothing after it asks. A window that only looks presses nothing.
#[test]
fn a_press_by_another_program_is_never_enough_by_itself() {
    let (mut page, services) = set_up();
    page.rt.update(|s, _| {
        *s.data.link = Link::Connected {
            modules: 4,
            ready: 4,
        };
        s.screen_reader.recorded = Some(Recorder::new(EPOCH));
    });
    settle(&mut page.rt, 2);
    played::activate(&mut page.rt, "option-2");
    assert_eq!(
        played::questions(&page.rt),
        ["Always allow what this card asks for"]
    );
    assert_eq!(page.check(), 0, "nothing is signed");
    assert_eq!(services.asked(), [""; 0]);
    played::answer(&mut page.rt, false);
    played::activate(&mut page.rt, "option-2");
    assert_eq!((page.check(), page.params().len()), (0, 1));
    played::answer(&mut page.rt, true);
    assert!(!played::says_to_press_again(&page.rt));
    assert_eq!((page.check(), page.params().len()), (1, 2));

    let (mut looks, services) = set_up();
    looks
        .rt
        .update(|s, _| s.windows.first_mut().gate.look_only());
    looks.digit("2");
    assert_eq!((looks.check(), looks.params().len()), (0, 1));
    assert_eq!(services.asked(), [""; 0]);
}
