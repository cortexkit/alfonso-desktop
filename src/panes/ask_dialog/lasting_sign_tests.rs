//! Lasting answers and ticks that are signed, from the card to the one answer
//! it gets, over Approvals' recorded cards. The key store is one in memory and
//! the service is what each test answers, so what a real check or a real
//! service would do isn't shown here.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_approval_key::{CheckOutcome, GuardKind};
use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::approval_key::DECLINED_APPROVAL;
use alfonso_core::panes::computer_check;
use alfonso_core::permission_sign::samples::cards::{NOW, edit, recorded, served};
use alfonso_core::wire::computers::{Device, Inventory};
use alfonso_core::wire::consent::{AnswerRequest, Answered, Update, card, transient_preview};
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::CallError;

use super::approval_view::signs;
use super::picks_scenes;
use crate::screen_tests::{click, settle, top_of, window_of};
use crate::source::approval_key::lasting::{Asked, Picked};
use crate::state::App;

pub(super) const EPOCH: u64 = 7;

pub(super) struct Page {
    pub(super) rt: Runtime<App>,
    /// How often the person was asked.
    checks: Arc<AtomicUsize>,
    sent: Rc<RefCell<Vec<Arc<AnswerRequest>>>>,
    /// The questions about ticks that wait for an answer.
    asked: Rc<RefCell<Vec<Asked>>>,
    /// What the service says to the next answers; with none left it is
    /// silent.
    pub(super) replies: Rc<RefCell<VecDeque<Result<Answered, String>>>>,
}

/// The card `served` open over a live connection, on a computer whose
/// approvals are set up or not.
pub(super) fn page(served: &Value, outcome: CheckOutcome, registered: bool) -> Page {
    page_asking(served, outcome, registered, GuardKind::PasswordOnly)
}

/// The same with a key store that asks as `guard` says.
pub(super) fn page_asking(
    served: &Value,
    outcome: CheckOutcome,
    registered: bool,
    guard: GuardKind,
) -> Page {
    let checks = Arc::new(AtomicUsize::new(0));
    let sent: Rc<RefCell<Vec<Arc<AnswerRequest>>>> = Rc::default();
    let asked: Rc<RefCell<Vec<Asked>>> = Rc::default();
    let replies: Rc<RefCell<VecDeque<Result<Answered, String>>>> = Rc::default();
    let said = replies.clone();
    let mut rt = window_of((1200., 1000.));
    let (served, count) = (served.clone(), checks.clone());
    let (wire, reads) = (sent.clone(), asked.clone());
    rt.update(move |s, tx| {
        s.model.source = Source::Live;
        s.model.now = NOW;
        s.test_clock = Some(Rc::new(Cell::new(NOW)));
        for (agent, name) in s.model.agents.iter_mut().zip(["Cedar", "Marble", "Birch"]) {
            agent.name = name.into();
            agent.id = format!("agent-{}", name.to_lowercase());
        }
        s.data.computers.inventory = Some(Inventory {
            fingerprint: Some(format!("1{}", "0".repeat(31))),
            name: Some("Studio".into()),
            devices: vec![Device {
                fingerprint: format!("2{}", "0".repeat(31)),
                name: Some("Laptop".into()),
                ..Device::default()
            }],
            ..Inventory::default()
        });
        s.data.sign_ins_transport_epoch = Some(EPOCH);
        s.test_page_key_asking(guard, EPOCH, outcome, registered, count);
        s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
            wire.borrow_mut().push(request.clone());
            said.borrow_mut().pop_front()
        }));
        s.panes.ask_dialog.picked_wire =
            Some(Box::new(move |asked| reads.borrow_mut().push(asked)));
        picks_scenes::install(s, &served);
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
    Page {
        rt,
        checks,
        sent,
        asked,
        replies,
    }
}

impl Page {
    fn element(&self, key: &str) -> Option<ElementInfo> {
        let mut drawn = self.rt.elements().into_iter();
        drawn.find(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    /// The row numbered `number` on the card.
    pub(super) fn answer(&self, number: usize) -> ElementInfo {
        let drawn = self.element(&format!("option-{number}"));
        drawn.unwrap_or_else(|| panic!("answer {number} is drawn"))
    }

    pub(super) fn says(&self, words: &str) -> bool {
        top_of(&self.rt, words).is_some()
    }

    pub(super) fn digit(&mut self, digit: &str) {
        self.rt.key(KeyEvent {
            key: Key::Text(digit.into()),
            mods: Mods::default(),
        });
        settle(&mut self.rt, 3);
    }

    pub(super) fn click(&mut self, key: &str) {
        let rect = self.element(key).unwrap_or_else(|| panic!("{key}")).rect;
        click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
    }

    /// The person answers the check, or nobody was asked for one.
    pub(super) fn check(&mut self) -> usize {
        let mut signed = 0;
        self.rt.update(|s, _| signed = s.test_lasting_signs());
        settle(&mut self.rt, 3);
        signed
    }

    /// Answers the oldest question about ticks with `reply`.
    pub(super) fn prepared(&mut self, reply: Result<&Value, CallError>) {
        let asked = self.asked.borrow_mut().remove(0);
        let reply = reply.map(|reply| serde_json::to_vec(reply).unwrap());
        let permissions = asked.card.picked(&asked.ticks, reply.as_deref());
        self.rt.update(move |s, _| {
            s.data.approval_keys.lasting.picked.push(Picked {
                asker: asked.asker,
                number: asked.number,
                permissions,
            });
        });
        settle(&mut self.rt, 3);
    }

    pub(super) fn relist(&mut self, served: &Value) {
        let card = card(served).unwrap();
        self.rt.update(move |s, _| {
            s.data.approvals.apply(Update::Changed(Box::new(card)));
            s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        });
        settle(&mut self.rt, 3);
    }

    pub(super) fn params(&self) -> Vec<Value> {
        let sent = self.sent.borrow();
        let body =
            |one: &Arc<AnswerRequest>| -> Value { serde_json::from_slice(one.body()).unwrap() };
        sent.iter().map(|one| body(one)["params"].clone()).collect()
    }

    pub(super) fn checks(&self) -> usize {
        self.checks.load(Ordering::Relaxed)
    }
}

fn option() -> Value {
    served(&recorded("option"))
}

fn local_choice() -> Value {
    let book: Value = serde_json::from_str(include_str!(
        "../../../fixtures/option-grant-v1.1/local-desktop.json"
    ))
    .unwrap();
    book["option_as_local_choice"].clone()
}

#[test]
fn a_local_choice_uses_the_service_words_and_goes_without_a_check_or_signature() {
    let case = local_choice();
    let mut page = page(
        &case["get"]["reply"]["result"],
        CheckOutcome::Approved,
        true,
    );
    page.rt
        .update(|s, _| s.data.approval_keys.settings.test_account(false));
    let reply = serde_json::to_vec(&case["answer"]["reply"]).unwrap();
    let (answer, _) = alfonso_core::wire::consent::answered(&reply).unwrap();
    page.replies.borrow_mut().push_back(Ok(answer));
    settle(&mut page.rt, 3);
    assert!(page.says("Always allow emails to anna@example.com on this computer"));
    assert!(!page.says(computer_check::badge()));
    page.digit("2");
    page.digit("2");
    let mut sent = page.params();
    assert_eq!(sent.len(), 1);
    let mut expected = case["answer"]["params"].clone();
    expected.as_object_mut().unwrap().remove("clientFeatures");
    let features = sent[0]
        .as_object_mut()
        .unwrap()
        .remove("clientFeatures")
        .unwrap();
    assert!(
        !features
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == "option-grant")
    );
    assert_eq!(sent, [expected]);
    assert_eq!(page.checks(), 0);
}

#[test]
fn a_card_drawn_before_joining_cannot_be_answered_after_joining() {
    let case = local_choice();
    let mut page = page(
        &case["get"]["reply"]["result"],
        CheckOutcome::Approved,
        true,
    );
    page.rt
        .update(|s, _| s.data.approval_keys.settings.test_account(false));
    settle(&mut page.rt, 3);
    page.digit("2");
    page.rt
        .update(|s, _| s.data.approval_keys.settings.observe_shared_choices(true));
    page.digit("2");
    assert!(page.params().is_empty());
    assert_eq!(page.checks(), 0);
    assert!(crate::gate::take_authorized().is_empty());
}

const SENTENCE: &str = "Cedar may send an email with Gmail";
/// Where and how long it counts, under the sentence.
const ON: &str = "On Studio and Laptop \u{b7} Until you revoke it";

#[test]
fn one_press_on_a_lasting_answer_is_one_check_and_one_signed_answer() {
    let mut page = page(&option(), CheckOutcome::Approved, true);
    assert!(
        page.says("Always allow emails to anna@example.com")
            && page.says(SENTENCE)
            && page.says(ON)
    );
    let always = page.answer(2);
    let spoken = always.label.unwrap();
    assert!(spoken.contains(&computer_check::badge_spoken(computer_check::badge())));
    assert!(spoken.contains(SENTENCE));

    page.digit("2");
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "lasting_card.allow");
    assert!(page.params().is_empty(), "nothing goes before the check");
    // Nothing else answers the card while the person is asked.
    assert!(!page.answer(1).focusable && !page.answer(3).focusable);
    page.digit("3");
    page.digit("3");
    assert_eq!(page.check(), 1);
    assert_eq!(page.checks(), 1);
    let sent = page.params();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["choiceId"], "always_exact");
    assert_eq!(
        sent[0]["grantSignatures"][0]["grant_id"],
        json!("01".repeat(16))
    );
    // It is on its way: no other press sends anything.
    page.digit("2");
    page.digit("1");
    assert_eq!((page.check(), page.params().len()), (0, 1));
}

/// The window that asks for the password takes the focus. The card's text
/// goes meanwhile, and reading it again before the answer is over would have
/// Approvals refuse the answer, which carries the text the person saw.
#[test]
fn a_cards_text_is_read_again_only_after_the_check_and_its_answer() {
    const TEXT: &str = "To: anna@example.com";
    for (outcome, sends) in [
        (CheckOutcome::Approved, true),
        (CheckOutcome::CancelledOrDeclined, false),
    ] {
        let mut card = option();
        card["transientPreview"] = json!({"label": "Email", "bytes": TEXT.len()});
        let mut page = page(&card, outcome, true);
        let opens = Rc::new(Cell::new(0_u8));
        let count = opens.clone();
        page.rt.window_focus(true);
        page.rt.update(move |s, _| {
            s.panes.ask_dialog.preview_wire = Some(Box::new(move |call| {
                count.set(count.get() + 1);
                let reply = json!({"result": {
                    "label": "Email",
                    "text": TEXT,
                    "challenge": format!("{:064x}", count.get()),
                }});
                Some(transient_preview::opened(
                    &call.card,
                    &serde_json::to_vec(&reply).unwrap(),
                ))
            }));
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        let ask_away = |page: &mut Page| {
            page.rt.window_focus(false);
            settle(&mut page.rt, 3);
            page.rt.window_focus(true);
            settle(&mut page.rt, 3);
        };
        ask_away(&mut page);
        page.rt.update(|s, _| {
            *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        });
        settle(&mut page.rt, 3);
        assert!(page.says(TEXT));
        let shown = opens.get();

        page.digit("2");
        assert!(page.params().is_empty());
        ask_away(&mut page);
        assert_eq!(opens.get(), shown, "the text was read under the check");
        assert_eq!(page.check(), 1);
        if sends {
            let sent = page.params();
            assert_eq!(sent.len(), 1);
            assert_eq!(sent[0]["previewChallenge"], format!("{shown:064x}"));
            ask_away(&mut page);
            assert_eq!(opens.get(), shown, "the answer is still on its way");
        } else {
            assert!(page.params().is_empty());
            assert_eq!(opens.get(), shown + 1);
            assert!(page.says(TEXT));
        }
    }
}

#[test]
fn a_check_that_isnt_answered_or_a_closed_card_sends_nothing() {
    let mut cancelled = page(&option(), CheckOutcome::CancelledOrDeclined, true);
    cancelled.digit("2");
    assert_eq!(cancelled.check(), 1);
    assert!(cancelled.says(DECLINED_APPROVAL));
    assert!(cancelled.params().is_empty());
    // The card is as it was, and another press asks again.
    cancelled.digit("2");
    assert_eq!((cancelled.check(), cancelled.checks()), (1, 2));
    drop(cancelled);

    let mut closed = page(&option(), CheckOutcome::Approved, true);
    closed.digit("2");
    closed.rt.update(crate::dialog::close);
    settle(&mut closed.rt, 3);
    closed.check();
    assert_eq!(closed.checks(), 0, "nobody is asked for a card that closed");
    assert!(closed.params().is_empty());
    assert!(
        closed
            .rt
            .state
            .data
            .approval_keys
            .lasting
            .checking
            .is_empty()
    );
}

#[test]
fn a_card_that_changes_while_the_person_is_asked_sends_nothing() {
    let mut page = page(&option(), CheckOutcome::Approved, true);
    page.digit("2");
    let mut other = option();
    edit(&mut other, 1, |payload, _, _| {
        payload["expires_at_ms"] = json!(1_800_000_000_000_i64);
    });
    page.relist(&other);
    assert_eq!(page.check(), 1);
    assert!(page.params().is_empty());
    assert!(page.says("Something changed while you were asked. Nothing was signed."));
    assert!(page.rt.elements().iter().any(|e| {
        e.text
            .as_deref()
            .is_some_and(|text| text.ends_with("Until 15 January 2027 at 08:00"))
    }));
}

#[test]
fn without_approvals_here_the_lasting_answer_says_why_and_the_others_work() {
    let mut page = page(&option(), CheckOutcome::Approved, false);
    assert!(page.says("Approvals aren\u{2019}t set up on this computer yet."));
    assert!(!page.answer(2).focusable);
    page.digit("2");
    assert!(crate::gate::take_attempted().is_empty());
    page.digit("1");
    page.digit("1");
    let sent = page.params();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["choiceId"], "send");
    assert_eq!(sent[0]["clientFeatures"], json!(["option-group"]));
    assert_eq!(page.checks(), 0);
}

#[test]
fn a_card_with_a_permission_it_may_not_carry_leaves_only_the_decline() {
    let mut served = option();
    served["options"][2]["grant"] = served["options"][1]["grant"].clone();
    let mut page = page(&served, CheckOutcome::Approved, true);
    for number in ["1", "2"] {
        page.digit(number);
        page.digit(number);
    }
    assert_eq!(page.check(), 0);
    assert!(page.params().is_empty());
    page.digit("3");
    page.digit("3");
    assert_eq!(page.params().len(), 1);
    assert_eq!(page.params()[0]["choiceId"], "decline");
}

#[test]
fn ticks_are_asked_about_after_each_change_and_only_the_last_answer_counts() {
    let case = recorded("section");
    let mut page = page(&served(&case), CheckOutcome::Approved, true);
    assert!(page.answer(1).focusable, "nothing ticked signs nothing");
    page.click("approval-pick-gmail-marble");
    page.click("approval-pick-gmail-cedar");
    let numbers: Vec<u64> = page.asked.borrow().iter().map(|one| one.number).collect();
    assert_eq!(numbers.len(), 2);
    assert!(!page.answer(1).focusable, "the button waits");
    // The answer for the earlier tick comes late and says nothing.
    let reply = case["picked_grants"]["reply"].clone();
    page.asked.borrow_mut().swap(0, 1);
    page.prepared(Ok(&reply));
    let line = page.rt.elements().into_iter().find_map(|e| {
        e.text.filter(|text| {
            text.contains("Cedar and Marble may") || text.contains("Marble and Cedar may")
        })
    });
    let line = line.expect("both stand in one sentence");
    assert!(!line.contains("Studio"), "the computers stand under it");
    assert!(page.says(ON));
    page.prepared(Ok(
        &json!({"result": {"grants": [], "picksDigest": "picks-1"}}),
    ));
    assert!(
        page.says(&line),
        "the earlier ticks' answer changes nothing"
    );

    page.digit("1");
    assert_eq!(page.check(), 1);
    let sent = page.params();
    let recorded = &case["answer"]["params"];
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["selections"], recorded["selections"]);
    assert_eq!(sent[0]["picksDigest"], recorded["picksDigest"]);
    assert_eq!(
        sent[0]["grantSignatures"][0]["grant_id"],
        recorded["grantSignatures"][0]["grant_id"]
    );
}

#[test]
fn ticks_that_couldnt_be_prepared_can_be_tried_again_or_taken_back() {
    let case = recorded("section");
    let mut page = page(&served(&case), CheckOutcome::Approved, true);
    page.click("approval-pick-gmail-cedar");
    page.prepared(Err(alfonso_core::wire::no_link()));
    assert!(page.says("Couldn\u{2019}t prepare the permissions."));
    assert!(!page.answer(1).focusable);
    page.click(signs::AGAIN);
    assert_eq!(page.asked.borrow().len(), 1);
    page.click("approval-pick-gmail-cedar");
    assert!(page.element(signs::SIGNS).is_none());
    page.digit("1");
    page.digit("1");
    let sent = page.params();
    assert_eq!(sent.len(), 1, "it installs without them");
    assert!(sent[0].get("grantSignatures").is_none());
    assert_eq!(page.checks(), 0);
}
