//! Installing Linear with Fonsos ticked, from the tick to the approval that
//! goes out with their signed permissions. The review is the recorded one of
//! that plugin, with what Service Connections would offer to sign added to its
//! list; the service is what each test answers, and the key store is one in
//! memory.

use std::sync::atomic::{AtomicUsize, Ordering};

use alfonso_approval_key::CheckOutcome;
use alfonso_core::approval_registration::Failure;
use alfonso_core::model::Source;
use alfonso_core::panes::approval_key::{DECLINED_APPROVAL, SET_UP_APPROVALS, SETTING_UP};
use alfonso_core::panes::computer_check;
use alfonso_core::panes::lasting::{ASKS_TWICE, full};
use alfonso_core::permission_sign::TICKED_AT_ONCE;
use alfonso_core::permission_sign::samples::reviews;
use alfonso_core::wire::computers::{Device, Inventory as Paired};
use alfonso_core::wire::paired_approval::{local::LocalRegistration, registration::ConfirmRefusal};
use rune::{ElementInfo, Key, KeyEvent, Mods};

use super::*;
use crate::panes::ask_dialog::approval_view::signs;
use crate::panes::catalog::review::{CANCEL, INSTALL, SET_UP};
use crate::screen_tests::click;

const EPOCH: u64 = 7;
const ADA: &str = "agent_0000000000000001";
const GRACE: &str = "agent_0000000000000002";

type Sent = Arc<Mutex<Vec<(Op, Value)>>>;
/// The service's answers that are still to come.
type Answers = Arc<Mutex<Vec<Result<Vec<u8>, CallError>>>>;

struct Page {
    rt: Runtime<App>,
    checks: Arc<AtomicUsize>,
    sent: Sent,
    /// What the service answers to each question about ticks, in turn.
    answers: Answers,
    review: Value,
}

/// The review with nothing ticked, of a package that is `certified` as
/// CortexKit's own or of another publisher's.
fn page(outcome: CheckOutcome, registered: bool, certified: bool) -> Page {
    page_with(outcome, registered, certified, 0, 2)
}

/// The options of the review's list with `more` beside the two Fonsos.
fn options(more: usize) -> Vec<String> {
    let more = (0..more).map(|n| format!("more-{n}"));
    [ADA.to_owned(), GRACE.to_owned()]
        .into_iter()
        .chain(more)
        .collect()
}

/// The same with `more` options in its list, whose first `signed` ones give a
/// permission each.
fn page_with(
    outcome: CheckOutcome,
    registered: bool,
    certified: bool,
    more: usize,
    signed: usize,
) -> Page {
    page_in(
        window_of((1280., 1000.)),
        outcome,
        registered,
        certified,
        more,
        signed,
    )
}

fn page_in(
    mut rt: Runtime<App>,
    outcome: CheckOutcome,
    registered: bool,
    certified: bool,
    more: usize,
    signed: usize,
) -> Page {
    let checks = Arc::new(AtomicUsize::new(0));
    let sent: Sent = Arc::default();
    let answers: Answers = Arc::default();
    let (count, calls, replies) = (checks.clone(), sent.clone(), answers.clone());
    let review = Arc::new(Mutex::new(Value::Null));
    let shown = review.clone();
    rt.update(move |s, _| {
        for (agent, (id, name)) in s
            .model
            .agents
            .iter_mut()
            .zip([(ADA, "Ada"), (GRACE, "Grace")])
        {
            agent.id = id.into();
            agent.name = name.into();
        }
        let now = s.model.now;
        *shown.lock().unwrap() = scenes::linear_signed(s, certified, more, |package| {
            let all = options(more);
            let signed: Vec<&str> = all[..signed].iter().map(String::as_str).collect();
            reviews::offer(&signed, package, now)
        });
        s.model.source = Source::Live;
        s.data.computers.inventory = Some(Paired {
            fingerprint: Some(reviews::COMPUTERS[0].into()),
            name: Some("Studio".into()),
            devices: vec![Device {
                fingerprint: reviews::COMPUTERS[1].into(),
                name: Some("Laptop".into()),
                ..Device::default()
            }],
            ..Paired::default()
        });
        s.data.sign_ins_transport_epoch = Some(EPOCH);
        s.test_page_key(EPOCH, outcome, registered, count);
        *s.windows.first_mut().gate = Gate::settled(crate::gate::now(s));
        Shown::quiet(&mut s.data.cloud_catalog).calls = Some(Arc::new(move |request| {
            let body: Value = serde_json::from_slice(&request.body()).unwrap();
            calls
                .lock()
                .unwrap()
                .push((request.op(), body["params"].clone()));
            match request.op() {
                Op::CatalogReviewPickedGrants if !replies.lock().unwrap().is_empty() => {
                    replies.lock().unwrap().remove(0)
                }
                _ => Err(CallError::OutcomeUnknown("no answer".into())),
            }
        }));
    });
    settle(&mut rt, 3);
    let _ = crate::gate::take_attempted();
    let _ = crate::gate::take_authorized();
    let review = review.lock().unwrap().clone();
    Page {
        rt,
        checks,
        sent,
        answers,
        review,
    }
}

impl Page {
    fn control(&self, key: &str) -> Option<ElementInfo> {
        let mut drawn = self.rt.elements().into_iter();
        drawn.find(|e| !e.exiting && e.key.as_deref() == Some(key))
    }

    fn click(&mut self, key: &str) {
        self.rt.frame(1.);
        let rect = self.control(key).unwrap_or_else(|| panic!("{key}")).rect;
        click(&mut self.rt, rect);
        settle(&mut self.rt, 4);
    }

    /// Ticks the Fonso `id`, whose question gets the answer for `ticked`.
    fn tick(&mut self, id: &str, ticked: &[&str]) {
        let reply = reviews::picked(&self.review, &json!({"alfonsos": ticked}), &|id| {
            if id == ADA { "Ada" } else { "Grace" }.into()
        });
        let reply = Ok(serde_json::to_vec(&reply).unwrap());
        self.answers.lock().unwrap().push(reply);
        self.click(&format!("approval-pick-alfonsos-{id}"));
    }

    /// Has the next question about ticks answered for `ticked`.
    fn answers_for(&self, ticked: &[String]) {
        let ticks = json!({"alfonsos": ticked});
        let reply = reviews::picked(&self.review, &ticks, &|id| id.to_owned());
        let reply = Ok(serde_json::to_vec(&reply).unwrap());
        self.answers.lock().unwrap().push(reply);
    }

    /// Ticks or unticks `options` one after the other, before the next frame.
    fn pick(&mut self, options: &[String]) {
        let (id, _) = drawn(&self.rt);
        let options = options.to_vec();
        self.rt.update(move |s, tx| {
            for option in &options {
                crate::panes::catalog::review::pick(s, id, "alfonsos", option, tx);
            }
        });
        settle(&mut self.rt, 4);
    }

    fn says(&self, words: &str) -> bool {
        let drawn = self.rt.elements();
        drawn
            .iter()
            .any(|e| !e.exiting && e.text.as_deref() == Some(words))
    }

    fn check(&mut self) -> usize {
        let mut signed = 0;
        self.rt.update(|s, _| signed = s.test_lasting_signs());
        settle(&mut self.rt, 4);
        signed
    }

    fn sent(&self, op: Op) -> Vec<Value> {
        let sent = self.sent.lock().unwrap();
        let ours = sent.iter().filter(|(one, _)| *one == op);
        ours.map(|(_, params)| params.clone()).collect()
    }

    fn ready(&self) -> bool {
        self.control(INSTALL)
            .is_some_and(|install| install.focusable)
    }
}

#[test]
fn the_plugin_install_ticks_go_unsigned_when_alfonso_has_not_joined() {
    let mut page = page(CheckOutcome::Approved, true, true);
    page.rt
        .update(|s, _| s.data.approval_keys.settings.test_account(false));
    settle(&mut page.rt, 3);
    page.click(&format!("approval-pick-alfonsos-{ADA}"));
    page.click(&format!("approval-pick-alfonsos-{GRACE}"));
    assert!(page.ready() && !page.says(computer_check::badge()));
    assert!(page.sent(Op::CatalogReviewPickedGrants).is_empty());
    page.click(INSTALL);
    assert_eq!(page.check(), 0);
    let sent = page.sent(Op::CatalogReviewApply);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["selections"], json!({"alfonsos": [ADA, GRACE]}));
    assert!(sent[0].get("grant_containers").is_none());
}

const BOTH: &str = "Ada and Grace may use this service with Linear";

#[test]
fn install_signs_what_the_ticks_give_once_and_sends_it_with_the_approval() {
    let mut page = page(CheckOutcome::Approved, true, true);
    page.tick(ADA, &[ADA]);
    page.tick(GRACE, &[ADA, GRACE]);
    assert!(page.says(BOTH), "{:?}", page.control(signs::SIGNS));
    assert_eq!(page.sent(Op::CatalogReviewPickedGrants).len(), 2);
    assert!(page.ready() && page.says(computer_check::badge()));
    assert!(!page.says(ASKS_TWICE));

    page.click(INSTALL);
    let passed = crate::gate::take_authorized();
    assert_eq!(passed.len(), 1);
    assert_eq!(passed[0].kind, "lasting_review.apply");
    assert!(page.sent(Op::CatalogReviewApply).is_empty());
    assert!(!page.ready() && page.says(computer_check::WAITING));
    page.click(INSTALL);

    assert_eq!(page.check(), 1);
    assert_eq!(page.checks.load(Ordering::Relaxed), 1);
    let sent = page.sent(Op::CatalogReviewApply);
    assert_eq!(sent.len(), 1);
    let ids: Vec<&Value> = sent[0]["grant_containers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| &one["grant_id"])
        .collect();
    assert_eq!(
        ids,
        [&json!(format!("{:032x}", 1)), &json!(format!("{:032x}", 2))]
    );
    assert_eq!(sent[0]["selections"], json!({"alfonsos": [ADA, GRACE]}));
    // The answer was lost. Nothing is signed or sent again by itself.
    settle(&mut page.rt, 10);
    assert_eq!(
        (page.check(), page.sent(Op::CatalogReviewApply).len()),
        (0, 1)
    );
}

#[test]
fn a_check_that_isnt_answered_or_a_changed_tick_sends_nothing() {
    let mut cancelled = page(CheckOutcome::CancelledOrDeclined, true, true);
    cancelled.tick(ADA, &[ADA]);
    cancelled.click(INSTALL);
    assert_eq!(cancelled.check(), 1);
    assert!(cancelled.says(DECLINED_APPROVAL));
    assert!(cancelled.sent(Op::CatalogReviewApply).is_empty());
    assert!(cancelled.ready(), "another press asks again");
    drop(cancelled);

    let mut changed = page(CheckOutcome::Approved, true, true);
    changed.tick(ADA, &[ADA]);
    changed.click(INSTALL);
    changed.tick(GRACE, &[ADA, GRACE]);
    changed.check();
    assert_eq!(changed.checks.load(Ordering::Relaxed), 0);
    assert!(changed.sent(Op::CatalogReviewApply).is_empty());
    drop(changed);

    let mut closed = page(CheckOutcome::Approved, true, true);
    closed.tick(ADA, &[ADA]);
    closed.click(INSTALL);
    closed.rt.update(crate::dialog::close);
    crate::dialog::discard::let_go(&mut closed.rt);
    closed.check();
    assert_eq!(closed.checks.load(Ordering::Relaxed), 0);
    assert!(closed.sent(Op::CatalogReviewApply).is_empty());
}

#[test]
fn what_cant_be_signed_says_why_and_installs_without_the_ticks() {
    let mut page = page(CheckOutcome::Approved, false, true);
    page.tick(ADA, &[ADA]);
    assert!(page.control(INSTALL).is_none());
    assert!(page.control(SET_UP).is_some_and(|button| button.focusable));
    assert!(page.says(SET_UP_APPROVALS) && !page.says(computer_check::badge()));
    assert!(page.says("Approvals aren\u{2019}t set up on this computer yet."));
    page.click(&format!("approval-pick-alfonsos-{ADA}"));
    assert!(page.ready() && !page.says(computer_check::badge()));
    page.click(INSTALL);
    let sent = page.sent(Op::CatalogReviewApply);
    assert_eq!(sent.len(), 1);
    assert!(sent[0].get("grant_containers").is_none());
    assert_eq!(page.checks.load(Ordering::Relaxed), 0);
}

/// Where this computer can't sign what is ticked, the page can still be left
/// in each way a person has: each asks about the ticks, and Discard closes it.
#[test]
fn a_page_that_cant_be_signed_can_be_left_in_every_way() {
    use crate::dialog::discard;
    use rune::{Key, KeyEvent, Mods};

    type Way = (&'static str, fn(&mut Page));
    fn press(page: &mut Page, key: Key) {
        page.rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
    }
    let ways: [Way; 5] = [
        ("Escape", |page| press(page, Key::Escape)),
        ("Cancel", |page| page.click(CANCEL)),
        ("Return on Cancel", |page| {
            page.rt.update(|_, tx| crate::ui::focus(tx, CANCEL));
            settle(&mut page.rt, 3);
            press(page, Key::Enter);
        }),
        ("the close button", |page| {
            page.click(crate::dialog::CLOSE_BUTTON)
        }),
        ("a press outside", |page| {
            click(&mut page.rt, [4., 500., 2., 2.]);
        }),
    ];
    for (name, leave) in ways {
        let mut page = page(CheckOutcome::Approved, false, true);
        page.tick(ADA, &[ADA]);
        page.tick(GRACE, &[ADA, GRACE]);
        assert!(!page.ready(), "{name}");
        assert!(page.control(INSTALL).is_none() && page.control(SET_UP).is_some());
        leave(&mut page);
        settle(&mut page.rt, 4);
        let state = &page.rt.state;
        let open = state.windows.first().dialog.is_some();
        assert!(
            !open || discard::asks(state, crate::state::FIRST),
            "{name} does nothing"
        );
        if open {
            discard::let_go(&mut page.rt);
        }
        assert!(page.rt.state.windows.first().dialog.is_none(), "{name}");
    }
}

#[test]
fn set_up_by_return_keeps_ticks_and_waits_for_a_separate_install_press() {
    let mut page = page(CheckOutcome::Approved, false, true);
    page.tick(ADA, &[ADA]);
    page.tick(GRACE, &[ADA, GRACE]);
    let _ = crate::gate::take_authorized();
    page.rt
        .update(|_, tx| tx.focus(crate::dialog::SURFACE, false));
    settle(&mut page.rt, 2);
    page.rt.key(KeyEvent {
        key: Key::Enter,
        mods: Mods::default(),
    });
    settle(&mut page.rt, 2);
    let passed = crate::gate::take_authorized();
    assert_eq!(
        passed.iter().map(|one| one.kind).collect::<Vec<_>>(),
        ["approval_key.local_setup"]
    );
    assert!(page.says(SETTING_UP) && page.says(BOTH));
    assert!(page.control(SET_UP).is_some_and(|button| !button.focusable));
    assert!(!page.says(computer_check::badge()));
    assert!(page.sent(Op::CatalogReviewApply).is_empty());
    page.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let (ticket, fingerprint) = keys.test_take_local_register().expect("one registration");
        assert!(keys.test_take_local_register().is_none());
        keys.test_local_registered(
            &ticket,
            Ok(LocalRegistration {
                fingerprint,
                registered_at_ms: 100,
                computer: None,
            }),
        );
    });
    settle(&mut page.rt, 3);
    assert!(page.ready() && page.says(computer_check::badge()) && page.says(BOTH));
    assert!(page.sent(Op::CatalogReviewApply).is_empty());
    assert_eq!(page.sent(Op::CatalogReviewPickedGrants).len(), 2);

    page.click(INSTALL);
    assert_eq!(page.check(), 1);
    let sent = page.sent(Op::CatalogReviewApply);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["selections"], json!({"alfonsos": [ADA, GRACE]}));
    let ids: Vec<_> = sent[0]["grant_containers"]
        .as_array()
        .unwrap()
        .iter()
        .map(|one| one["grant_id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "00000000000000000000000000000001",
            "00000000000000000000000000000002"
        ]
    );
}

#[test]
fn set_up_declined_brings_back_the_button_and_the_reason() {
    let mut page = page(CheckOutcome::Approved, false, true);
    page.tick(ADA, &[ADA]);
    page.click(SET_UP);
    let reason = "The check was cancelled.";
    page.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let (ticket, _) = keys.test_take_local_register().expect("setup started");
        keys.test_local_registered(
            &ticket,
            Err(Failure::Refused(ConfirmRefusal::Unconfirmed {
                code: "confirmation_declined".to_owned(),
                sentence: reason.to_owned(),
                declined: true,
            })),
        );
    });
    settle(&mut page.rt, 3);
    assert!(page.control(SET_UP).is_some_and(|button| button.focusable));
    assert!(page.says(reason));
    assert!(page.sent(Op::CatalogReviewApply).is_empty());
}

#[test]
fn closing_while_setup_is_out_retires_its_seat_and_installs_nothing() {
    let mut page = page(CheckOutcome::Approved, false, true);
    page.tick(ADA, &[ADA]);
    page.click(SET_UP);
    let request = page.rt.state.data.approval_keys.test_planned();
    assert_eq!(
        request
            .iter()
            .filter(|&&one| one == "local register")
            .count(),
        1
    );
    page.rt.update(crate::dialog::close);
    crate::dialog::discard::let_go(&mut page.rt);
    settle(&mut page.rt, 3);
    page.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let (ticket, fingerprint) = keys
            .test_take_local_register()
            .expect("the request already planned");
        assert!(keys.test_local_orphaned(&ticket));
        keys.test_local_registered(
            &ticket,
            Ok(LocalRegistration {
                fingerprint,
                registered_at_ms: 100,
                computer: None,
            }),
        );
    });
    settle(&mut page.rt, 3);
    assert!(page.control(SET_UP).is_none() && page.control(INSTALL).is_none());
    assert!(page.sent(Op::CatalogReviewApply).is_empty());
}

#[test]
fn screen_reader_set_up_asks_for_this_window_and_no_install() {
    use crate::source::screen_reader::played;
    use crate::test_support::two_windows;
    let (rt, other) = two_windows();
    let mut page = page_in(rt, CheckOutcome::Approved, false, true, 0, 2);
    page.tick(ADA, &[ADA]);
    page.rt.update(|s, _| {
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        };
    });
    played::begin_on_its_link(&mut page.rt);
    played::activate(&mut page.rt, SET_UP);
    assert_eq!(
        played::questions(&page.rt),
        ["Set up approvals on this computer"]
    );
    assert!(
        !page
            .rt
            .state
            .data
            .approval_keys
            .test_planned()
            .contains(&"local register")
    );
    played::answer(&mut page.rt, true);
    assert!(played::says_to_press_again(&page.rt));
    assert_eq!(
        page.rt
            .with_window(&other, |window| window.accessibility_action(
                SET_UP,
                rune::accesskit::Action::Click,
                None
            )),
        Some(false)
    );
    assert!(
        !page
            .rt
            .state
            .data
            .approval_keys
            .test_planned()
            .contains(&"local register")
    );
    played::activate(&mut page.rt, SET_UP);
    assert_eq!(
        crate::gate::take_authorized()
            .iter()
            .map(|one| one.kind)
            .collect::<Vec<_>>(),
        ["approval_key.local_setup"]
    );
    assert!(
        page.rt
            .state
            .data
            .approval_keys
            .test_planned()
            .contains(&"local register")
    );
    assert!(page.sent(Op::CatalogReviewApply).is_empty());
}

#[test]
fn a_package_of_another_publisher_says_that_two_checks_come() {
    let mut page = page(CheckOutcome::Approved, true, false);
    assert!(!page.says(ASKS_TWICE), "nothing ticked signs nothing");
    page.tick(ADA, &[ADA]);
    assert!(page.says(ASKS_TWICE));
    page.answers
        .lock()
        .unwrap()
        .push(Err(CallError::NotSent("no link".into())));
    page.click(&format!("approval-pick-alfonsos-{GRACE}"));
    assert!(page.says("Couldn\u{2019}t prepare the permissions."));
    assert!(!page.ready());
}

#[test]
fn once_as_much_is_ticked_as_one_press_signs_no_more_can_be() {
    let mut page = page_with(CheckOutcome::Approved, true, true, TICKED_AT_ONCE, 2);
    let ticked = options(TICKED_AT_ONCE - 2);
    page.answers_for(&ticked);
    let picked = |page: &Page| match &*page.rt.state.windows.first().dialog {
        Some(Dialog::CatalogReview(opened)) => {
            opened.dialog.reviewed().unwrap().picked()["alfonsos"].clone()
        }
        _ => panic!("no review is open"),
    };
    page.pick(&ticked);
    assert_eq!(picked(&page), ticked);
    assert!(page.says(&full()) && page.ready());
    let asked = page.sent(Op::CatalogReviewPickedGrants).len();
    let over = format!("more-{}", TICKED_AT_ONCE - 1);
    page.pick(std::slice::from_ref(&over));
    assert_eq!(picked(&page), ticked, "one more isn't ticked");
    assert_eq!(page.sent(Op::CatalogReviewPickedGrants).len(), asked);
    // Another one can take the place of one that is taken away.
    page.pick(&["more-0".into(), over]);
    assert_eq!(picked(&page).len(), TICKED_AT_ONCE);
}

/// One list with a permission for each of 45 Fonsos, all ticked.
#[test]
fn one_press_signs_for_all_45_fonsos_of_one_list() {
    let mut page = page_with(CheckOutcome::Approved, true, true, 43, 45);
    let ticked = options(43);
    page.answers_for(&ticked);
    page.pick(&ticked);
    assert!(page.ready() && !page.says(&full()));
    page.click(INSTALL);
    assert_eq!(page.check(), 1);
    assert_eq!(page.checks.load(Ordering::Relaxed), 1);
    let sent = page.sent(Op::CatalogReviewApply);
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0]["grant_containers"].as_array().unwrap().len(), 45);
}
