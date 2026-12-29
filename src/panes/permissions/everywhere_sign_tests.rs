//! Confirming and allowing again on the Permissions page, from the press on
//! a row to the call that publishes, over Approvals' recorded replies. The
//! key store is one in memory, and the service is what each test answers, so
//! what a real check or a real service would do isn't shown here.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_approval_key::CheckOutcome;
use alfonso_core::gate::Gate;
use alfonso_core::panes::approval_key::{CANT_CONFIRM_NOW, DECLINED_APPROVAL};
use alfonso_core::panes::lasting::NOT_PREPARED;
use alfonso_core::panes::permissions::everywhere::asked as words;
use alfonso_core::permission_sign::samples::{
    FOUR, NOW, decoded, four, lift_alone, list_for, list_of, published, recorded,
};
use alfonso_core::permission_sign::{Offered, offer_for_tests};
use alfonso_core::wire::Op;
use alfonso_core::wire::permissions::inventory;
use rune::Runtime;
use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::dialog::{Dialog, permission_confirm};
use crate::panes::device_approvals::calls::{Calls, land_op, requests};
use crate::screen_tests::{click, keyboard_at, settle, top_of, window_of};

const PANE: u64 = 2;
const EPOCH: u64 = 7;

struct Page {
    rt: Runtime<App>,
    /// How often the person was asked.
    checks: Arc<AtomicUsize>,
    _offered: Offered,
}

/// The page with the list `list` over a live connection.
fn page_with(list: &Value, outcome: CheckOutcome, registered: bool) -> Page {
    let offered = offer_for_tests(true);
    let checks = Arc::new(AtomicUsize::new(0));
    let mut rt = window_of((1280., 1000.));
    let (list, asked) = (list.clone(), checks.clone());
    rt.update(move |s, tx| {
        s.model.source = alfonso_core::model::Source::Live;
        s.model.now = NOW;
        s.test_clock = Some(Rc::new(Cell::new(NOW)));
        s.data.sign_ins_transport_epoch = Some(EPOCH);
        s.test_page_key(EPOCH, outcome, registered, asked);
        s.data.apply_permission_inventory(inventory(&list));
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
        *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
    });
    settle(&mut rt, 3);
    let _ = crate::gate::take_authorized();
    Page {
        rt,
        checks,
        _offered: offered,
    }
}

fn page(list: &Value) -> Page {
    page_with(list, CheckOutcome::Approved, true)
}

fn refusal(code: &str) -> CallError {
    CallError::Module(ErrorBody::new(code, "refused"))
}

impl Page {
    fn has(&self, key: &str) -> bool {
        self.rect(key).is_some()
    }

    fn rect(&self, key: &str) -> Option<[f32; 4]> {
        let mut drawn = self.rt.elements().into_iter();
        drawn
            .find(|e| !e.exiting && e.key.as_deref() == Some(key))
            .map(|e| e.rect)
    }

    fn click(&mut self, key: &str) {
        let rect = self.rect(key).unwrap_or_else(|| panic!("{key} is drawn"));
        click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
    }

    fn says(&self, words: &str) -> bool {
        top_of(&self.rt, words).is_some()
    }

    /// The button on the row `id`.
    fn ask(&self, id: &str) -> String {
        let held = self.rt.state.data.permissions.inventory.as_ref().unwrap();
        let grant = held.shown().find(|grant| grant.id == id).unwrap();
        shared::ask_key(PANE, &grant.identity().unwrap())
    }

    /// Answers the oldest call of `op` that waits.
    fn answer(&mut self, op: Op, reply: Result<&Value, CallError>) {
        let reply = reply.map(|reply| serde_json::to_vec(reply).unwrap());
        land_op(&mut self.rt, op, reply);
        settle(&mut self.rt, 3);
    }

    fn prepared(&mut self, reply: &Value) {
        self.answer(Op::PermissionsPrepare, Ok(reply));
    }

    /// The person answers the check, or nobody was asked for one.
    fn check(&mut self) -> usize {
        let mut signed = 0;
        self.rt.update(|s, _| signed = s.test_page_signs());
        settle(&mut self.rt, 3);
        signed
    }

    fn list(&mut self, list: &Value) {
        let list = list.clone();
        self.rt
            .update(move |s, _| s.data.apply_permission_inventory(inventory(&list)));
        settle(&mut self.rt, 3);
    }

    /// What went out with `op`.
    fn sent(&self, op: Op) -> Vec<Value> {
        let sent = requests(&self.rt).into_iter();
        sent.filter(|(one, _)| *one == op)
            .map(|(_, body)| body["params"].clone())
            .collect()
    }

    fn counts(&self) -> [usize; 3] {
        [
            self.sent(Op::PermissionsPrepare).len(),
            self.checks.load(Ordering::Relaxed),
            self.sent(Op::FleetRecordPublish).len(),
        ]
    }

    fn open(&self) -> bool {
        matches!(
            &*self.rt.state.windows.first().dialog,
            Some(Dialog::PermissionConfirm(_))
        )
    }

    fn focus(&mut self, key: &str) {
        let key = key.to_owned();
        self.rt.update(move |_, tx| tx.focus(key, false));
        settle(&mut self.rt, 2);
    }

    fn press(&mut self, key: Key) {
        self.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(&mut self.rt, 3);
    }
}

/// The page over the recorded `exchange`, with the dialog for its row `id`
/// open and prepared.
fn ready(exchange: &Value, id: &str, outcome: CheckOutcome) -> Page {
    let mut page = page_with(&list_for(exchange), outcome, true);
    let ask = page.ask(id);
    page.click(&ask);
    page.prepared(&exchange["reply"]);
    page
}

fn one() -> Value {
    recorded("confirm", "/one_permission/prepare")
}

const SENTENCE: &str = "Cedar may send email with Gmail to anna@example.com.";

#[test]
fn one_confirmation_is_one_prepare_one_check_and_one_publish() {
    let exchange = one();
    let mut page = page(&list_for(&exchange));
    assert!(page.says("Needs your confirmation on this computer"));
    let ask = page.ask(FOUR[0]);
    page.click(&ask);
    assert!(page.open());
    assert_eq!(
        page.sent(Op::PermissionsPrepare),
        [exchange["params"].clone()]
    );
    page.click(permission_confirm::CONFIRM);
    assert_eq!(
        page.counts(),
        [1, 0, 0],
        "nothing stands there to confirm yet"
    );
    page.prepared(&json!({"result": exchange["reply"]}));
    assert!(page.says("Confirm this permission?") && page.says(SENTENCE));
    assert!(page.says("Studio and Laptop"));
    assert_eq!(page.counts(), [1, 0, 0]);

    page.click(permission_confirm::CONFIRM);
    assert!(page.says(words::WAITING));
    let passed = crate::gate::take_authorized();
    let [operation] = passed.as_slice() else {
        panic!("one operation: {passed:?}")
    };
    assert_eq!(operation.kind, "permissions.confirm");
    // A second press while the first is on its way does nothing.
    page.click(permission_confirm::CONFIRM);
    assert_eq!(page.check(), 1);
    assert!(page.says(words::SENDING));
    page.click(permission_confirm::CONFIRM);
    assert_eq!(page.check(), 0);
    assert_eq!(page.counts(), [1, 1, 1]);
    assert!(crate::gate::take_authorized().is_empty());

    let sent = page.sent(Op::FleetRecordPublish).remove(0);
    let containers = &sent["containers_b64url"];
    assert_eq!(containers.as_array().unwrap().len(), 1);
    let container: Value = serde_json::from_slice(&decoded(&containers[0])).unwrap();
    let record = decoded(&exchange["reply"]["records"][0]["record_b64url"]);
    assert_eq!(serde_json::to_vec(&container["record"]).unwrap(), record);
    let digest = published(containers)["records"][0]["record_digest"].clone();
    assert!(operation.choice.contains(digest.as_str().unwrap()));

    page.answer(Op::FleetRecordPublish, Ok(&published(containers)));
    assert!(!page.open(), "it closes once everything arrived");
    assert_eq!(
        page.sent(Op::PermissionsList).len(),
        1,
        "the list is read once"
    );
    assert_eq!(page.counts(), [1, 1, 1]);
}

#[test]
fn four_rows_are_confirmed_with_one_check_and_one_call() {
    let exchange = four();
    let mut page = page(&list_for(&exchange));
    assert!(page.says("4 permissions need your confirmation on this computer"));
    page.click(&shared::ask_all_key(PANE));
    page.prepared(&exchange["reply"]);
    assert!(page.says("Confirm 4 permissions?"));
    assert!(!page.says("These belong together."));
    page.click(permission_confirm::CONFIRM);
    assert_eq!(page.check(), 1);
    let sent = page.sent(Op::FleetRecordPublish).remove(0);
    let containers = &sent["containers_b64url"];
    assert_eq!(
        containers.as_array().unwrap().len(),
        3,
        "one for each record"
    );
    page.answer(Op::FleetRecordPublish, Ok(&published(containers)));
    assert!(!page.open());
    assert_eq!(page.counts(), [1, 1, 1]);
}

#[test]
fn a_record_with_a_second_row_shows_both() {
    let exchange = recorded("confirm", "/several_rows_of_one_record/prepare");
    let page = ready(&exchange, FOUR[2], CheckOutcome::Approved);
    let asked = page.sent(Op::PermissionsPrepare).remove(0);
    assert_eq!(
        asked["targets"].as_array().unwrap().len(),
        1,
        "one was pressed"
    );
    assert!(page.says("Confirm 2 permissions?") && page.says("These belong together."));
    assert!(page.says(SENTENCE));
    assert!(page.says("Marble may send email with Gmail to anna@example.com."));
}

#[test]
fn changed_rows_leave_and_the_rest_needs_a_press_of_its_own() {
    let exchange = four();
    let mut page = page(&list_for(&exchange));
    page.click(&shared::ask_all_key(PANE));
    let changed = |ids: &[&str]| {
        let rows = ids.iter().map(|id| json!({"module": "plexus", "id": id}));
        json!({"outcome": "refused", "code": "row_changed", "targets": rows.collect::<Vec<_>>()})
    };
    page.prepared(&changed(&FOUR[2..]));
    let two = recorded("confirm", "/two_records/prepare");
    let asked = page.sent(Op::PermissionsPrepare);
    assert_eq!(asked.len(), 2);
    assert_eq!(asked[1], two["params"], "only what is left");
    page.prepared(&two["reply"]);
    assert!(page.says("2 of them changed meanwhile and aren\u{2019}t in here any more."));
    assert_eq!(page.check(), 0, "nothing goes on by itself");
    assert_eq!(page.counts(), [2, 0, 0]);

    // The list says something else about both while the dialog stands open.
    page.list(&list_of(&[]));
    assert!(page.says("All of them changed meanwhile. Nothing was signed."));
    assert!(!page.has(permission_confirm::CONFIRM));
    page.click(permission_confirm::CLOSE);
    assert!(!page.open());

    let mut page = self::page(&list_for(&exchange));
    page.click(&shared::ask_all_key(PANE));
    page.prepared(&changed(&FOUR));
    assert!(page.says("All of them changed meanwhile. Nothing was signed."));
    assert_eq!(page.counts(), [1, 0, 0]);
}

#[test]
fn each_refusal_of_the_check_or_the_service_says_so_and_sends_nothing_more() {
    let exchange = one();
    for (outcome, words) in [
        (CheckOutcome::CancelledOrDeclined, DECLINED_APPROVAL),
        (CheckOutcome::Unavailable, CANT_CONFIRM_NOW),
    ] {
        let mut page = ready(&exchange, FOUR[0], outcome);
        page.click(permission_confirm::CONFIRM);
        page.check();
        assert!(page.says(words), "{words}");
        assert!(page.says(SENTENCE), "it can be pressed again");
        assert_eq!(page.counts(), [1, 1, 0]);
    }

    let mut page = ready(&exchange, FOUR[0], CheckOutcome::Approved);
    page.click(permission_confirm::CONFIRM);
    page.check();
    let refused = refusal("elicitation_request_conflict");
    page.answer(Op::FleetRecordPublish, Err(refused));
    assert!(page.says(words::REFUSED));
    assert_eq!(page.counts(), [2, 1, 1], "prepared again, and no more");

    let mut page = self::page(&list_for(&exchange));
    let ask = page.ask(FOUR[0]);
    page.click(&ask);
    page.answer(Op::PermissionsPrepare, Err(refusal("internal")));
    assert!(page.says(NOT_PREPARED) && !page.has(permission_confirm::CONFIRM));
    page.click(permission_confirm::TRY_AGAIN);
    page.prepared(&exchange["reply"]);
    assert!(page.says(SENTENCE));
    assert_eq!(page.counts(), [2, 0, 0]);

    // No approval key of this app is registered here.
    let mut page = page_with(&list_for(&exchange), CheckOutcome::Approved, false);
    let ask = page.ask(FOUR[0]);
    page.click(&ask);
    page.prepared(&exchange["reply"]);
    assert!(page.says(words::NOT_SET_UP) && page.says(SENTENCE));
    page.click(permission_confirm::CONFIRM);
    assert_eq!(page.check(), 0);
    assert_eq!(page.counts(), [1, 0, 0]);
}

#[test]
fn a_lost_answer_is_never_sent_again_and_the_list_is_read() {
    let exchange = one();
    let mut page = ready(&exchange, FOUR[0], CheckOutcome::Approved);
    page.click(permission_confirm::CONFIRM);
    page.check();
    let lost = CallError::OutcomeUnknown("lost".into());
    page.answer(Op::FleetRecordPublish, Err(lost));
    assert!(page.says(words::UNKNOWN));
    assert!(!page.has(permission_confirm::CONFIRM));
    assert_eq!(page.sent(Op::PermissionsList).len(), 1);
    settle(&mut page.rt, 30);
    assert_eq!(page.counts(), [1, 1, 1]);
    page.click(permission_confirm::CLOSE);
    assert!(!page.open());
    assert_eq!(page.counts(), [1, 1, 1]);
}

#[test]
fn a_dialog_closed_or_replaced_while_the_person_is_asked_signs_nothing() {
    let exchange = one();
    let mut page = ready(&exchange, FOUR[0], CheckOutcome::Approved);
    page.click(permission_confirm::CONFIRM);
    page.click(permission_confirm::CANCEL);
    assert!(!page.open());
    assert_eq!(page.check(), 1);
    assert_eq!(page.counts(), [1, 0, 0], "nobody is asked any more");
    // The next opening asks again and takes nothing over.
    let ask = page.ask(FOUR[0]);
    page.click(&ask);
    assert_eq!(page.counts(), [2, 0, 0]);
    assert!(!page.says(SENTENCE));

    // The connection is another one, so what was prepared on it is gone.
    let mut page = ready(&exchange, FOUR[0], CheckOutcome::Approved);
    page.click(permission_confirm::CONFIRM);
    page.rt
        .update(|s, _| s.data.sign_ins_transport_epoch = Some(EPOCH + 1));
    settle(&mut page.rt, 3);
    assert!(page.says(words::CHANGED));
    page.check();
    assert_eq!(page.counts(), [2, 0, 0]);
}

/// Another answer to the same question, made a moment later: every word is
/// the same and the bytes aren't.
#[test]
fn a_press_on_a_button_drawn_for_other_bytes_signs_nothing() {
    let exchange = one();
    let mut page = ready(&exchange, FOUR[0], CheckOutcome::Approved);
    let rect = page.rect(permission_confirm::CONFIRM).unwrap();
    let (x, y) = (rect[0] + rect[2] / 2., rect[1] + rect[3] / 2.);
    page.rt.pointer_move(x, y);
    page.rt.pointer_down(x, y);
    let later = "/one_permission/confirmed_on_a_second_device/prepare/reply";
    page.rt
        .update(|s, _| s.data.sign_ins_transport_epoch = Some(EPOCH + 1));
    settle(&mut page.rt, 3);
    page.rt
        .update(|s, _| s.data.sign_ins_transport_epoch = Some(EPOCH));
    page.prepared(&recorded("confirm", later));
    while page.sent(Op::PermissionsPrepare).len() > 2 && !page.says(SENTENCE) {
        page.prepared(&recorded("confirm", later));
    }
    assert!(page.says(SENTENCE));
    page.rt.pointer_up(x, y);
    settle(&mut page.rt, 3);
    assert_eq!(page.check(), 0);
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(page.sent(Op::FleetRecordPublish).len(), 0);
}

#[test]
fn a_no_is_lifted_by_itself_and_says_where_it_goes_away() {
    let exchange = lift_alone("no-1");
    let mut page = ready(&exchange, "no-1", CheckOutcome::Approved);
    assert!(page.says("Let these Fonsos ask again?"));
    assert!(page.says("No Fonso may send email with Gmail to press@example.com."));
    assert!(page.says(
        "This \u{201c}no\u{201d} goes away on Studio and Laptop. They will ask you the next time."
    ));
    assert_eq!(
        page.sent(Op::PermissionsPrepare),
        [exchange["params"].clone()]
    );
    page.click(permission_confirm::CONFIRM);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "permissions.lift");
    page.check();
    let sent = page.sent(Op::FleetRecordPublish).remove(0);
    page.answer(
        Op::FleetRecordPublish,
        Ok(&published(&sent["containers_b64url"])),
    );
    assert!(!page.open());
    assert_eq!(page.counts(), [1, 1, 1]);
}

#[test]
fn the_keyboard_alone_confirms() {
    let exchange = one();
    let mut page = page(&list_for(&exchange));
    let ask = page.ask(FOUR[0]);
    page.focus(&ask);
    page.press(Key::Enter);
    assert!(page.open());
    page.prepared(&exchange["reply"]);
    // Return alone confirms nothing: the keyboard is on no button.
    page.press(Key::Enter);
    assert_eq!(page.check(), 0);
    let mut tabs = 0;
    while keyboard_at(&page.rt).as_deref() != Some(permission_confirm::CONFIRM) {
        assert!(tabs < 8, "Tab reaches the main button");
        page.press(Key::Tab);
        tabs += 1;
    }
    page.press(Key::Enter);
    assert_eq!(page.check(), 1);
    assert_eq!(page.counts(), [1, 1, 1]);
    page.press(Key::Escape);
    assert!(!page.open(), "Escape closes it while it is on its way");
    let sent = page.sent(Op::FleetRecordPublish).remove(0);
    page.answer(
        Op::FleetRecordPublish,
        Ok(&published(&sent["containers_b64url"])),
    );
    assert_eq!(
        page.sent(Op::PermissionsList).len(),
        1,
        "the list is read all the same"
    );
}

#[test]
fn the_page_shows_shared_status_without_signing_controls_or_features() {
    let asks_for_it = || {
        let read = crate::source::permission_reads::ListCall {
            since: None,
            options: alfonso_core::wire::call_options(),
        };
        let params = read.params();
        let features = params["clientFeatures"].as_array().unwrap();
        features.contains(&"permissions-sign".into())
    };
    let on = offer_for_tests(true);
    assert!(asks_for_it());
    drop(on);
    assert!(!asks_for_it());

    let waiting = list_for(&four());
    let refused = list_for(&lift_alone("no-1"));
    let waiting = waiting["modules"][0]["grants"].as_array().unwrap();
    let refused = refused["modules"][0]["grants"].as_array().unwrap();
    let rows = [waiting[0].clone(), waiting[1].clone(), refused[0].clone()];
    let list = list_of(&rows);
    let mut rt = window_of((1280., 1000.));
    rt.update(move |s, _| {
        s.model.source = alfonso_core::model::Source::Live;
        s.model.now = NOW;
        s.test_clock = Some(Rc::new(Cell::new(NOW)));
        s.data.apply_permission_inventory(inventory(&list));
        crate::pane_outside(s, Component::Permissions);
        s.computer_calls = Some(Calls::default());
    });
    settle(&mut rt, 3);
    assert!(top_of(&rt, everywhere::CONFIRM_ROW).is_none());
    assert!(top_of(&rt, "Confirm all\u{2026}").is_none());
    assert!(top_of(&rt, everywhere::ALLOW_AGAIN_ROW).is_none());
    assert!(top_of(&rt, "Needs your confirmation on this computer").is_some());
    assert!(top_of(&rt, everywhere::NOT_ALLOWED_LOCKED).is_some());
    assert!(
        requests(&rt)
            .iter()
            .all(|(op, _)| { !matches!(op, Op::PermissionsPrepare | Op::FleetRecordPublish) })
    );
}
