//! Window tests of what a list of models offers while the vault keeps keys
//! from routing: one press files one request, its card opens over the dialog,
//! and the list is read again once the card was answered. The test stands in
//! for the vault, Approvals and routing; nothing leaves the window.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use alfonso_core::gate::Gate;
use alfonso_core::model::Source;
use alfonso_core::panes::keys_withheld::{ALLOW, NOT_LISTED, OPEN, TOO_OLD};
use alfonso_core::wire::Op;
use alfonso_core::wire::access_request::{Answer, Permission};
use alfonso_core::wire::consent::{self, Update};
use alfonso_core::wire::health::ModuleNames;
use alfonso_core::wire::vault_cards::home;
use rune::{ElementInfo, Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use super::{Dialog, agent_scenes, model};
use crate::panes::ask_dialog::vault_access_scenes::{CONFIRMED_HOME, routing_record};
use crate::screen_tests::{click, let_pass, rect_of, settle, window_of};
use crate::source::{VaultHomeReply, vault_access};
use crate::state::App;

const BUTTON: &str = "model-keys-withheld";
const GROUP: &str = "llm-gateway";
const SENTENCE: &str = "AI Model Routing isn’t allowed to see your company gateway keys, so it can’t offer their models.";
const APPROVED: &str = "Approved. It can use this access now.";

fn gateway() -> Permission {
    Permission::offered("striatum", GROUP).unwrap()
}

/// Routing's answer: no model while `groups` are withheld, and one once none
/// is.
fn list(groups: &[&str]) -> Value {
    let mut reply = json!({"result": {
        "catalog_version": "41", "runner_module": "thalamus-harness", "models": [],
    }});
    if groups.is_empty() {
        reply["result"]["models"] = json!([{
            "provider": "acme", "model": "claude-by-acme", "service_tiers": ["standard"],
        }]);
    } else {
        reply["result"]["empty"] = json!({"reason": "keys_withheld", "categories": groups});
    }
    reply
}

struct Rig {
    rt: Runtime<App>,
    /// What routing answers from now on.
    list: Rc<RefCell<Value>>,
    /// How many times it was asked.
    reads: Rc<Cell<usize>>,
}

/// The model dialog of a Fonso on this computer, open on an empty list.
fn rig() -> Rig {
    let mut rt = window_of((1440., 900.));
    let shown = Rc::new(RefCell::new(list(&[GROUP])));
    let reads = Rc::new(Cell::new(0));
    let (answers, count) = (shown.clone(), reads.clone());
    rt.update(move |s, _| {
        let id = agent_scenes::agent(s, true);
        *s.windows.first_mut().focus = id.clone();
        *s.windows.first_mut().window_active = true;
        s.show_alone(id);
        vault_access::sample(&mut s.data);
        s.data.vault_access.sent = Some(Vec::new());
        let modules = json!({"op": "catalog.list", "generation": 1, "modules": [{
            "module_id": "striatum", "display_name": "AI Model Routing",
            "roles": [], "control_ops": [],
        }]});
        let modules = serde_json::from_value(modules).unwrap();
        s.data
            .apply_module_names(ModuleNames::from_catalog(&modules));
        s.data.agent_dialogs.calls = Some(Box::new(move |op, _| {
            assert_eq!(op, Op::RoutingHeadChoices, "only routing's list is read");
            count.set(count.get() + 1);
            Ok(answers.borrow().to_string().into_bytes())
        }));
        s.panes.ask_dialog.set_test_vault_home_read(|serial| {
            Some(VaultHomeReply {
                serial,
                home: home::decode(CONFIRMED_HOME),
            })
        });
        s.panes.ask_dialog.approval_wire =
            Some(Box::new(|_| panic!("no answer goes past the vault")));
    });
    settle(&mut rt, 3);
    let id = rt.state.windows.first().focus.clone();
    rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
    rt.update(|s, tx| model::open(s, &id, tx));
    settle(&mut rt, 4);
    let _ = crate::gate::take_authorized();
    Rig {
        rt,
        list: shown,
        reads,
    }
}

impl Rig {
    fn find(&self, key: &str) -> Option<ElementInfo> {
        let mut elements = self.rt.elements().into_iter();
        elements.find(|e| e.key.as_deref() == Some(key) && !e.exiting)
    }

    fn says(&self, words: &str) -> bool {
        let elements = self.rt.elements();
        elements
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words))
    }

    fn button(&self) -> ElementInfo {
        self.find(BUTTON).expect("the button")
    }

    #[track_caller]
    fn offers(&self, label: &str) {
        assert_eq!(self.button().label.as_deref(), Some(label));
    }

    /// A press that isn't the second of a double click.
    fn press(&mut self) {
        let_pass(&mut self.rt, 1.);
        let rect = self.button().rect;
        click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
    }

    fn key(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut self.rt, 3);
    }

    /// The keys of the requests that went out.
    fn sent(&self) -> Vec<String> {
        let sent = self.rt.state.data.vault_access.sent.as_ref().unwrap();
        assert!(sent.iter().all(|(asked, _)| *asked == gateway()));
        sent.iter().map(|(_, key)| key.clone()).collect()
    }

    fn vault_says(&mut self, answer: Answer) {
        self.rt.update(move |s, _| {
            let now = crate::gate::now(s);
            vault_access::answered(&mut s.data, gateway(), answer, now);
            s.wake_for_poll();
        });
        settle(&mut self.rt, 3);
    }

    /// The card is on this computer's list, or no card is any more.
    fn card_waits(&mut self, waits: bool) {
        self.rt.update(move |s, _| {
            let cards = waits.then(|| consent::card(&routing_record(GROUP)).unwrap());
            s.data
                .approvals
                .apply(Update::All(cards.into_iter().collect()));
            s.model.asks = crate::source::model(&s.data, s.model.now).asks;
            s.wake_for_poll();
        });
        settle(&mut self.rt, 4);
    }

    fn card_open(&self) -> bool {
        matches!(&*self.rt.state.windows.first().dialog,
            Some(Dialog::Ask(opened)) if opened.id == "el_1")
    }

    fn dialog_open(&self) -> bool {
        matches!(
            &*self.rt.state.windows.first().dialog,
            Some(Dialog::Model(_))
        )
    }
}

fn refused(code: &str, later: bool) -> Answer {
    Answer::Refused {
        code: code.into(),
        later,
    }
}

#[test]
fn one_press_files_one_request_and_its_card_opens_over_the_list() {
    let mut rig = rig();
    assert!(rig.says(SENTENCE));
    rig.offers(ALLOW);
    rig.press();
    assert_eq!(rig.sent().len(), 1);
    assert_eq!(crate::gate::take_authorized(), [gateway().request()]);
    // While the vault hasn't answered the button takes nothing, and keeps the
    // keyboard.
    rig.press();
    rig.key(Key::Enter);
    assert_eq!(rig.sent().len(), 1);
    assert!(rig.dialog_open());

    rig.vault_says(Answer::Filed);
    assert!(rig.dialog_open(), "its card isn't listed yet");
    rig.card_waits(true);
    assert!(rig.card_open());
    assert!(rig.says("Give AI Model Routing more access?"));

    // Closed without an answer, the list stands again as it was.
    rig.key(Key::Escape);
    assert!(rig.dialog_open());
    assert!(rig.says(SENTENCE));
    rig.offers(OPEN);
    rig.press();
    assert!(rig.card_open());
    assert_eq!(rig.sent().len(), 1, "opening it asks for nothing");
    assert_eq!(crate::gate::take_authorized(), []);
    assert_eq!(rig.reads.get(), 1, "nothing was answered yet");
}

/// The yes is given on the card, with one check. The list is read again when
/// it comes back into sight and once more two seconds after the yes, because
/// routing takes a moment to notice, and then never again by itself.
#[test]
fn a_yes_on_the_card_brings_the_models() {
    let mut rig = rig();
    let approved = json!({"result": {
        "state": "approved", "request_id": "7c".repeat(32), "result": {"grant_created": true},
    }});
    let answered =
        include_bytes!("../../fixtures/vault-access-cards-served-v1/answer-phone-allow-reply.json");
    let replies = RefCell::new(vec![answered.to_vec(), approved.to_string().into_bytes()]);
    let calls: Rc<RefCell<Vec<Op>>> = Rc::default();
    let called = calls.clone();
    rig.rt.update(move |s, _| {
        s.model.source = Source::Live;
        s.panes.ask_dialog.set_test_vault_wire(move |op, _| {
            let (sender, receiver) = oneshot::channel();
            called.borrow_mut().push(op);
            let reply = replies.borrow_mut().pop().expect("two calls at most");
            sender.send(Ok(reply)).unwrap();
            receiver
        });
    });
    rig.press();
    rig.vault_says(Answer::Filed);
    rig.card_waits(true);
    assert!(rig.card_open());
    let_pass(&mut rig.rt, 1.);
    rig.key(Key::Text("1".into()));
    for _ in 0..80 {
        if rig.says(APPROVED) {
            break;
        }
        rig.rt.frame(0.01);
    }
    assert!(rig.says(APPROVED));
    assert_eq!(*calls.borrow(), [Op::VaultAccessApprove, Op::ConsentAnswer]);

    rig.key(Key::Escape);
    assert!(rig.dialog_open());
    assert_eq!(rig.reads.get(), 2);
    assert!(rig.says(SENTENCE), "routing hasn't noticed yet");
    *rig.list.borrow_mut() = list(&[]);
    let_pass(&mut rig.rt, 2.5);
    settle(&mut rig.rt, 3);
    assert_eq!(rig.reads.get(), 3);
    assert!(!rig.says(SENTENCE));
    assert!(rig.find(BUTTON).is_none());
    let_pass(&mut rig.rt, 60.);
    assert_eq!(rig.reads.get(), 3, "nothing is read on and on");
    assert_eq!(rig.sent().len(), 1);
}

/// After the first group is allowed, the sentence names the rest and the
/// button asks for the next.
#[test]
fn several_groups_are_asked_for_one_at_a_time() {
    let mut rig = rig();
    *rig.list.borrow_mut() = list(&["media-provider"]);
    rig.card_waits(true);
    rig.offers(OPEN);
    rig.card_waits(false);
    assert_eq!(rig.reads.get(), 2);
    assert!(rig.says(
        "AI Model Routing isn’t allowed to see your keys for voice and pictures, so it can’t offer their models."
    ));
    rig.offers(ALLOW);
    rig.press();
    let media = Permission::offered("striatum", "media-provider").unwrap();
    assert_eq!(crate::gate::take_authorized(), [media.request()]);
}

#[test]
fn a_request_that_waits_already_opens_its_card() {
    let mut rig = rig();
    rig.press();
    rig.vault_says(Answer::Waits);
    rig.card_waits(true);
    assert!(rig.card_open());
    assert_eq!(rig.sent().len(), 1);
}

#[test]
fn a_permission_that_stands_already_only_has_the_list_read() {
    let mut rig = rig();
    rig.press();
    *rig.list.borrow_mut() = list(&[]);
    rig.vault_says(Answer::Given);
    assert_eq!(rig.reads.get(), 2);
    assert!(rig.dialog_open() && !rig.says(SENTENCE));
    assert!(rig.find(BUTTON).is_none());
}

#[test]
fn a_refusal_stands_beside_the_button_and_a_press_asks_anew() {
    let mut rig = rig();
    rig.press();
    rig.vault_says(refused("invalid_category_name", false));
    assert!(rig.says("The vault refused this."));
    rig.offers(ALLOW);
    let_pass(&mut rig.rt, 30.);
    assert_eq!(rig.sent().len(), 1, "nothing goes again by itself");
    rig.press();
    let sent = rig.sent();
    assert_eq!(sent.len(), 2);
    assert_ne!(sent[0], sent[1], "the refused request is over");
    assert!(!rig.says("The vault refused this."));

    // An older vault doesn't know the request, so nothing more is offered.
    rig.vault_says(refused("unknown_method", false));
    assert!(rig.says(TOO_OLD) && rig.says(SENTENCE));
    assert!(rig.find(BUTTON).is_none());
}

/// Nobody knows whether the request arrived. Only the person's next press
/// asks again, for the very same request.
#[test]
fn a_lost_answer_sends_nothing_again_by_itself() {
    let mut rig = rig();
    let lost = "Credential Vault didn’t answer in time.";
    rig.press();
    rig.vault_says(Answer::Lost(lost.into()));
    assert!(rig.says(lost));
    rig.offers(ALLOW);
    let_pass(&mut rig.rt, 60.);
    assert_eq!(rig.sent().len(), 1);
    assert_eq!(crate::gate::take_authorized().len(), 1);
    rig.press();
    let sent = rig.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0], sent[1]);
    assert_eq!(crate::gate::take_authorized().len(), 1);

    // The first one arrived after all, and its card comes on its own.
    rig.vault_says(Answer::Lost(lost.into()));
    rig.card_waits(true);
    rig.offers(OPEN);
    assert!(!rig.says(lost));
}

#[test]
fn the_keyboard_alone_asks_and_opens_the_request() {
    let mut rig = rig();
    for _ in 0..8 {
        if rig.button().focused {
            break;
        }
        rig.key(Key::Tab);
    }
    assert!(rig.button().focused, "Tab reaches the button");
    let_pass(&mut rig.rt, 1.);
    rig.key(Key::Enter);
    assert_eq!(rig.sent().len(), 1);
    assert!(rig.button().focused, "it keeps the keyboard while it waits");
    rig.vault_says(Answer::Filed);
    rig.card_waits(true);
    assert!(rig.card_open());
    rig.key(Key::Escape);
    rig.offers(OPEN);
    assert!(rig.button().focused, "the keyboard is back where it was");
    rig.key(Key::Enter);
    assert!(rig.card_open());
    assert_eq!(rig.sent().len(), 1);
}

/// The card opens by itself only for the window as it was pressed, soon after.
#[test]
fn a_card_that_comes_later_opens_nothing() {
    // The person closed the dialog meanwhile.
    let mut left = rig();
    left.press();
    left.key(Key::Escape);
    assert!(!left.dialog_open());
    left.vault_says(Answer::Filed);
    left.card_waits(true);
    assert!(left.rt.state.windows.first().dialog.is_none());

    // The vault said that it waits, and no list has it for a while.
    let mut late = rig();
    late.press();
    late.vault_says(Answer::Filed);
    let_pass(&mut late.rt, 11.);
    settle(&mut late.rt, 2);
    assert!(late.says(NOT_LISTED));
    late.card_waits(true);
    assert!(late.dialog_open());
    late.offers(OPEN);
    assert!(!late.says(NOT_LISTED));
}

#[test]
fn a_vault_that_doesnt_take_requests_gets_no_button() {
    let mut rig = rig();
    rig.rt.update(|s, _| {
        *s.data.local_vault = Default::default();
    });
    settle(&mut rig.rt, 3);
    assert!(rig.says(SENTENCE));
    assert!(rig.find(BUTTON).is_none());
    // A card that waits can be opened all the same.
    rig.card_waits(true);
    rig.offers(OPEN);
}

/// Every place with an empty list offers the same button, whose one press
/// asks for the same. A paired computer's list only says where to allow it.
#[test]
fn every_empty_list_has_the_button_and_a_paired_computers_has_none() {
    for (scene, key) in [
        ("model-keys-withheld", BUTTON),
        ("newalf-hire-keys-withheld", "hire-keys-withheld"),
        ("quick-form-keys-withheld", "quick-keys-withheld"),
        ("import049-walk-keys-withheld", "import049-model-0"),
        (
            "harness-move-keys-withheld",
            "details-harness-keys-withheld",
        ),
        ("quick-form-keys-withheld-elsewhere", ""),
    ] {
        let mut rt = window_of((1440., 900.));
        let show = crate::scene_table::picture_scenes()
            .iter()
            .find(|(name, _)| *name == scene)
            .unwrap_or_else(|| panic!("no scene {scene}"))
            .1;
        rt.update(|s, _| {
            show(s);
            s.data.vault_access.sent = Some(Vec::new());
        });
        settle(&mut rt, 4);
        rt.update(|s, _| *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s)));
        settle(&mut rt, 1);
        let words: Vec<String> = rt
            .elements()
            .iter()
            .filter_map(|e| Some(e.text.as_deref()?.to_owned()))
            .collect();
        let says = |start: &str| words.iter().any(|words| words.starts_with(start));
        if key.is_empty() {
            assert!(says("AI Model Routing on "), "{scene}: {words:?}");
            assert!(words.iter().any(|words| words.ends_with("Allow it there.")));
            assert!(!words.iter().any(|words| words == ALLOW), "{scene}");
            continue;
        }
        assert!(says("AI Model Routing isn’t allowed to see "), "{scene}");
        let rect = rect_of(&rt, key).unwrap_or_else(|| panic!("{scene}: no button"));
        if scene == "harness-move-keys-withheld" {
            // Once its window takes presses, a Fonso's details read where it
            // may move to, which a picture can't answer. The details' own
            // tests press this button.
            continue;
        }
        click(&mut rt, rect);
        settle(&mut rt, 2);
        let sent = rt.state.data.vault_access.sent.as_ref().unwrap();
        assert_eq!(sent.len(), 1, "{scene}");
        assert_eq!(sent[0].0, gateway(), "{scene}");
    }
}
