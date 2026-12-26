//! The first Approve on a card that asks to change this computer's own
//! settings, over the same service. The Credential Vault has no part in
//! such a card, so nothing waits for it.

use alfonso_core::panes::approval_key as words;
use alfonso_core::wire::health::ModuleNames;

use super::service::COMPUTER;
use super::*;

const APPROVE: &str = "option-1";

fn served() -> Value {
    let sample: Value = serde_json::from_str(include_str!(
        "../../../../../../../../../fixtures/config-plan-local-v1.1/dedup-key.json"
    ))
    .unwrap();
    let mut card = sample["operator_reads"][0]["reply"]["result"]["records"][0].clone();
    card["createdAtMs"] = json!(NOW - 60_000);
    card["expiresAtMs"] = json!(NOW + 240_000);
    card
}

/// A window with that card open while no key of this desktop is registered.
pub(super) struct Card {
    /// Gone before the window, whose signing waits for its answer.
    pub(super) prompt: Prompt,
    pub(super) w: Window,
    pub(super) service: Service,
    pub(super) id: String,
    _runtime: tokio::runtime::Runtime,
    _on: Switched,
}

fn card() -> Card {
    card_over(input::window())
}

pub(super) fn card_over(mut w: Window) -> Card {
    let on = switch(true);
    let runtime = daemon_runtime();
    reset_store(&mut w, true);
    let prompt = prompt(&mut w);
    let service = Service::install(&mut w, &runtime, vec![served()]);
    w.linked();
    let shown = consent::card_from_bytes(&serde_json::to_vec(&served()).unwrap()).unwrap();
    let id = shown.id.clone();
    w.rt.update(|s, _| {
        let catalog = json!({"generation": 1, "modules": [{
            "module_id": "cingulate", "ready": true, "roles": [], "control_ops": [],
            "nonce_verified": true,
            "capabilities": {
                "provides": ["config-plan-local/v1"], "requires": [], "must_never_reach": [],
            },
        }]});
        s.data.apply_module_names(ModuleNames::from_catalog(
            &serde_json::from_value(catalog).unwrap(),
        ));
        s.data.projects.registry = Some(
            serde_json::from_value(json!({
                "workspaces": [{"workspaceId": "example-workspace", "name": "Example workspace"}],
                "projects": [{"projectId": "example-project", "name": "Example project"}],
            }))
            .unwrap(),
        );
        s.model.now = NOW;
        display(s, None, vec![shown]);
    });
    w.open(&id);
    settle_gate(&mut w);
    let mut c = Card {
        w,
        service,
        prompt,
        id,
        _runtime: runtime,
        _on: on,
    };
    c.shows(TWICE);
    c.rest();
    let _ = crate::gate::take_authorized();
    c.service.forget_calls();
    c
}

impl Card {
    #[track_caller]
    pub(super) fn shows(&mut self, line: &str) {
        let deadline = Instant::now() + Duration::from_secs(8);
        while !self.says(line) {
            assert!(Instant::now() < deadline, "never saw {line}");
            self.w.rt.frame(0.);
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// A press on Approve, or what stands in its place, some time after any
    /// press before it: at once would be the second click of a double click.
    pub(super) fn press(&mut self) {
        self.w.rt.frame(1.);
        press(&mut self.w, APPROVE);
    }

    fn says(&self, line: &str) -> bool {
        self.w.rt.elements().into_iter().any(|element| {
            !element.exiting
                && (element.text.as_deref() == Some(line) || element.label.as_deref() == Some(line))
        })
    }

    pub(super) fn rest(&mut self) {
        for _ in 0..40 {
            self.w.rt.frame(0.);
            thread::sleep(Duration::from_millis(2));
        }
    }

    #[track_caller]
    pub(super) fn asked_for(&mut self, op: &str) {
        let service = &self.service;
        self.w.until(op, |_| service.count(op) == 1);
    }

    #[track_caller]
    pub(super) fn asks_the_person(&mut self) {
        let prompt = &self.prompt;
        self.w.until("the second question", |_| prompt.asked() == 1);
        self.w.rt.frame(0.);
    }

    /// What left since the press; the vault hears of the key beside it.
    #[track_caller]
    fn left(&mut self, expected: &[&str]) {
        self.rest();
        let mut calls = self.service.calls();
        calls.retain(|op| op != TOLD);
        assert_eq!(calls, expected);
    }
}

#[test]
fn one_press_sets_up_and_approves_this_computers_settings() {
    let mut c = card();
    assert!(c.says(words::APPROVE) && !c.says(words::SET_UP_APPROVALS));
    let row = rect_of(&c.w.rt, APPROVE).unwrap();
    // The vault never answers, and nothing waits for it.
    let _vault = c.service.holds(TOLD);
    let registration = c.service.holds(REGISTER);
    c.press();
    c.asked_for(REGISTER);
    c.shows(KEY_LINE);
    assert!(c.says(words::SETTING_UP));
    assert_eq!(rect_of(&c.w.rt, APPROVE), Some(row), "nothing moves");
    // Neither answer takes a press meanwhile.
    c.press();
    press(&mut c.w, "option-2");
    press(&mut c.w, "option-2");
    let list = c.service.holds(LIST);
    let _ = registration.send(Say::Usual);
    c.asked_for(LIST);
    c.shows(MOMENT);
    assert_eq!(rect_of(&c.w.rt, APPROVE), Some(row), "nothing moves");
    let _ = list.send(Say::Usual);
    c.asks_the_person();
    c.shows(REQUEST_LINE);
    assert_eq!(rect_of(&c.w.rt, APPROVE), Some(row), "nothing moves");
    assert_eq!(c.service.count(ANSWER), 0);
    c.prompt.answer(CheckOutcome::Approved);
    c.asked_for(ANSWER);
    c.left(&[REGISTER, LOCAL, LIST, ANSWER]);
    assert_eq!(c.prompt.asked(), 1);
    let sent = &c.service.params(ANSWER)[0];
    assert_eq!(sent["elicitationId"], c.id.as_str());
    assert_eq!(sent["choiceId"], "approve");
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let statement = URL_SAFE_NO_PAD
        .decode(sent["statement"].as_str().unwrap())
        .unwrap();
    let statement: Value = serde_json::from_slice(&statement).unwrap();
    assert_eq!(statement["computer"], COMPUTER);
    assert_eq!(statement["elicitation_id"], c.id.as_str());
    let used = crate::gate::take_authorized();
    assert_eq!(used.len(), 1, "one press: {used:?}");
    assert_eq!(used[0].kind, "approval_key.first_allow");
}

#[test]
fn saying_no_to_either_question_leaves_the_card_to_approve() {
    let mut c = card();
    c.service.says(REGISTER, Say::declined());
    c.press();
    c.shows(NOT_CONFIRMED);
    c.left(&[REGISTER]);
    assert!(!c.service.registered());

    let mut c = card();
    c.press();
    c.asks_the_person();
    c.prompt.answer(CheckOutcome::CancelledOrDeclined);
    c.shows(NOT_CONFIRMED);
    c.left(&[REGISTER, LOCAL, LIST]);
    assert!(c.service.registered() && !c.says(TWICE));
    // Set up now, the card asks once.
    c.press();
    let prompt = &c.prompt;
    c.w.until("the ordinary question", |_| prompt.asked() == 2);
    assert_eq!(c.service.count(REGISTER), 1);
}

#[test]
fn a_card_that_changed_or_left_meanwhile_is_never_signed() {
    for changed in [true, false] {
        let mut c = card();
        let mut other = served();
        other["configPlan"]["plan_digest"] = json!(format!("sha256:{}", "0".repeat(64)));
        c.service
            .list(changed.then_some(other).into_iter().collect());
        c.press();
        c.shows(words::UNSENT);
        c.left(&[REGISTER, LOCAL, LIST]);
        assert_eq!(c.prompt.asked(), 0);
    }
}

#[test]
fn closing_the_card_ends_the_approval_and_not_the_set_up() {
    let mut c = card();
    let registration = c.service.holds(REGISTER);
    c.press();
    c.asked_for(REGISTER);
    c.w.close();
    c.w.rt.frame(0.);
    let _ = registration.send(Say::Usual);
    c.asked_for(LOCAL);
    c.left(&[REGISTER, LOCAL]);
    assert_eq!((c.prompt.asked(), opened_serial(c.w.state())), (0, 0));
}

#[test]
fn a_typed_confirmation_is_answered_on_the_card_and_goes_on() {
    let mut c = card();
    c.service.says(REGISTER, Say::typed());
    c.press();
    c.shows(CHALLENGE);
    // Confirm stands in Approve's place, readied by its first press as
    // every card's set-up step.
    c.press();
    if c.service.count(REGISTER) == 1 {
        c.press();
    }
    c.asks_the_person();
    c.prompt.answer(CheckOutcome::Approved);
    c.asked_for(ANSWER);
    c.left(&[REGISTER, REGISTER, LOCAL, LIST, ANSWER]);
}

#[test]
fn a_connection_lost_meanwhile_sends_nothing() {
    for op in [REGISTER, LOCAL, LIST] {
        let mut c = card();
        let _held = c.service.holds(op);
        c.press();
        c.asked_for(op);
        c.service.drops(&mut c.w);
        c.rest();
        assert_eq!((c.prompt.asked(), c.service.count(ANSWER)), (0, 0), "{op}");
        assert_eq!(c.service.count(REGISTER), 1, "{op}");
    }
}

#[test]
fn after_turning_approvals_off_the_card_offers_set_up_alone() {
    let mut c = card();
    c.w.rt
        .update(|s, _| s.data.approval_keys.test_turned_off(true));
    c.shows(words::SET_UP_APPROVALS);
    assert!(c.says(words::HERE_NOT_SET_UP) && !c.says(TWICE));
    c.w.rt.frame(0.);
    c.press();
    c.press();
    c.asked_for(LOCAL);
    c.left(&[REGISTER, LOCAL]);
    assert_eq!(c.prompt.asked(), 0);
}
