//! Apply on a limit for all computers while this computer's approvals aren't
//! set up yet: one press sets them up, has the change reviewed as always,
//! and publishes it if it is still the change that was pressed.

use alfonso_core::{
    approval_registration::first_allow::{Switched, switch},
    panes::approval_key::first_allow::{NOT_CONFIRMED, Step, TWICE},
    wire::computers::Inventory,
};

use super::{
    samples::Register,
    service::{KEY_STATUS, REGISTER, TYPED},
    *,
};
use crate::source::settings_reads::shared::{NOT_SENT, NOT_SET_UP};

const PLAN: &str = "config.plan";
const PUBLISH: &str = "fleet.setting_publish";

/// A staged limit under review in a window whose key is registered nowhere.
struct First {
    w: Window,
    from: usize,
    _on: Switched,
}

fn first(register: Register, outcome: CheckOutcome) -> First {
    first_at(register, outcome, (1440., 900.))
}

fn first_at(register: Register, outcome: CheckOutcome, size: (f32, f32)) -> First {
    let on = switch(true);
    let mut samples = Samples::new();
    samples.register = Some(register);
    let mut w = Window::at_size(outcome, samples, size);
    show_shared(&mut w.rt);
    stage(&mut w.rt);
    let consumer = w.service.consumer.clone();
    w.rt.update(|s, _| {
        let live = Shown::peek(&s.live).as_ref().unwrap();
        assert!(live.consumer.set(consumer).is_ok());
        s.data.computers.inventory = Some(Inventory {
            fingerprint: Some("c0ffee00c0ffee00c0ffee00c0ffee00".into()),
            name: None,
            devices: vec![],
            unpaired_hub: None,
            local_network_refused: false,
            ..Inventory::default()
        });
        let keys = &mut s.data.approval_keys;
        let (found, _) = store::look(&keys.store, &keys.opener);
        keys.registration = Rules::new(found);
        keys.system = System::Mac;
        keys.manual_replies = false;
        keys.test_look();
    });
    review(&mut w.rt);
    until(&mut w.rt, "this computer's own registration", |rt| {
        let rules = &rt.state.data.approval_keys.registration;
        rules.prepare_local_setup().is_some()
    });
    let from = w.service.calls().len();
    First { w, from, _on: on }
}

impl First {
    #[track_caller]
    fn offered(&mut self) -> String {
        until(&mut self.w.rt, "Apply with the first-time line", |rt| {
            frame(&rt.state, Frame::FirstApply)
        });
        let apply = control(&mut self.w.rt, "budget-shared-action-");
        assert_eq!(apply.label.as_deref(), Some("Apply"));
        apply.key.unwrap()
    }

    #[track_caller]
    fn press(&mut self) {
        let apply = self.offered();
        let _ = crate::gate::take_authorized();
        self.from = self.w.service.calls().len();
        Input::Pointer.press(&mut self.w.rt, &apply);
    }

    /// The registration and the writes that left since the press, and the
    /// plan the change was reviewed with.
    fn left(&mut self) -> Vec<String> {
        for _ in 0..30 {
            self.w.rt.frame(0.);
            thread::sleep(Duration::from_millis(2));
        }
        self.w.service.calls()[self.from..]
            .iter()
            .map(|call| call.operation().to_owned())
            .filter(|op| matches!(op.as_str(), REGISTER | KEY_STATUS | PLAN | PUBLISH))
            .collect()
    }

    fn asked(&self) -> usize {
        self.w.prompts.lock().unwrap().len()
    }
}

#[test]
fn one_apply_sets_up_reviews_and_publishes_the_pressed_limit() {
    let mut f = first(Register::Takes, CheckOutcome::Approved);
    f.offered();
    assert!(dialog_words(&f.w.rt, TWICE));
    assert!(dialog_words(&f.w.rt, "$12.00") && dialog_words(&f.w.rt, "$20.00"));
    f.press();
    f.w.await_publish("the one publication");
    assert_eq!(f.left(), [REGISTER, KEY_STATUS, PLAN, PUBLISH]);
    f.w.check_prompt();
    let sent = &f.w.publishes()[0];
    f.w.samples
        .check_publish(sent, &f.w.public, &f.w.fingerprint);
    let used = crate::gate::take_authorized();
    assert_eq!(used.len(), 1, "one press: {used:?}");
    assert_eq!(used[0].kind, "approval_key.first_allow");
    f.w.service.answer_publish();
    let own = owner(&f.w.rt.state).unwrap();
    until(&mut f.w.rt, "the published record", |rt| {
        published(&rt.state, own).is_some()
    });
}

#[test]
fn saying_no_to_either_question_changes_no_limit() {
    let mut f = first(Register::Declined, CheckOutcome::Approved);
    f.press();
    until(&mut f.w.rt, NOT_CONFIRMED, |rt| {
        dialog_words(rt, NOT_CONFIRMED)
    });
    assert_eq!(f.left(), [REGISTER]);
    assert_eq!(f.asked(), 0);
    f.offered();

    let mut f = first(Register::Takes, CheckOutcome::CancelledOrDeclined);
    f.press();
    until(&mut f.w.rt, NOT_CONFIRMED, |rt| {
        dialog_words(rt, NOT_CONFIRMED)
    });
    assert_eq!(f.left(), [REGISTER, KEY_STATUS, PLAN]);
    assert_eq!(f.asked(), 1);
    assert!(!dialog_words(&f.w.rt, TWICE));
}

/// The amounts the person saw changed before the review was prepared.
#[test]
fn another_current_limit_ends_the_first_apply() {
    let mut f = first(Register::Takes, CheckOutcome::Approved);
    let mut other = Samples::new();
    other.day(2, 14, None);
    f.w.service.replace_pair(&other);
    f.press();
    for _ in 0..200 {
        f.w.rt.frame(0.);
        thread::sleep(Duration::from_millis(2));
    }
    let left = f.left();
    assert!(!left.contains(&PUBLISH.to_owned()), "{left:?}");
    assert_eq!(f.asked(), 0, "never signed");
    assert!(!frame(&f.w.rt.state, Frame::First(Step::Moment)));
}

#[test]
fn closing_the_review_ends_the_change_and_not_the_set_up() {
    let mut f = first(Register::Takes, CheckOutcome::Approved);
    f.press();
    button(&mut f.w.rt, "budget-shared-back");
    let left = f.left();
    assert!(!left.contains(&PUBLISH.to_owned()), "{left:?}");
    assert_eq!(f.asked(), 0);
    assert!(f.w.rt.state.windows.first().dialog.is_none());
}

#[test]
fn a_typed_confirmation_is_answered_in_the_review_and_goes_on() {
    let mut f = first(Register::Typed, CheckOutcome::Approved);
    f.press();
    until(&mut f.w.rt, TYPED, |rt| dialog_words(rt, TYPED));
    let confirm = control(&mut f.w.rt, "budget-shared-action-");
    assert_eq!(confirm.label.as_deref(), Some("Confirm"));
    Input::Pointer.press(&mut f.w.rt, &confirm.key.unwrap());
    f.w.await_publish("the one publication");
    assert_eq!(f.left(), [REGISTER, REGISTER, KEY_STATUS, PLAN, PUBLISH]);
}

/// Another window of Alfonso became active, or this one moved.
#[test]
fn leaving_the_window_ends_the_change() {
    for moved in [true, false] {
        let mut f = first(Register::Takes, CheckOutcome::Approved);
        f.press();
        until(&mut f.w.rt, "the set-up under way", |rt| {
            frame(&rt.state, Frame::First(Step::Key { numbered: true }))
                || frame(&rt.state, Frame::First(Step::Moment))
        });
        f.w.rt.update(|s, _| {
            let window = s.windows.first_id();
            use crate::source::approval_key::first_allow;
            if moved {
                first_allow::window_unsettled(s, window);
            } else {
                s.open_test_window("beside");
                let other = s.windows.id_of(Some("beside"));
                first_allow::window_activated(s, other);
            }
        });
        until(&mut f.w.rt, NOT_SENT, |rt| dialog_words(rt, NOT_SENT));
        let left = f.left();
        assert!(!left.contains(&PUBLISH.to_owned()), "{left:?}");
        assert_eq!(f.asked(), 0);
    }
}

/// Without a current amount the page really read, or once the person turned
/// approvals off here, the review leads to the Computers page as before.
#[test]
fn the_computers_page_stays_the_way_without_a_read_amount_or_after_turning_off() {
    for off in [true, false] {
        let mut f = first(Register::Takes, CheckOutcome::Approved);
        f.offered();
        f.w.rt.update(|s, _| {
            if off {
                s.data.approval_keys.test_turned_off(true);
            } else {
                Shown::apply(&mut s.data.settings_reads, |inbox| {
                    inbox.levels.due.insert(limits::key())
                });
            }
        });
        until(&mut f.w.rt, NOT_SET_UP, |rt| dialog_words(rt, NOT_SET_UP));
        control(&mut f.w.rt, "budget-shared-set-up");
        assert_eq!(f.left(), Vec::<String>::new());
    }
}

/// Every step of a first Apply, brought there by the same presses, whole at
/// both sizes. `SHARED_BUDGET_CAPTURE` naming a folder, each is drawn there.
#[test]
fn every_step_is_drawn_whole_at_both_sizes() {
    let out = std::env::var_os("SHARED_BUDGET_CAPTURE").map(std::path::PathBuf::from);
    let moment = Step::Moment.line();
    let key = Step::Key { numbered: true }.line();
    let request = Step::Request { numbered: true }.line();
    let steps: [(&str, Register, CheckOutcome, &str); 7] = [
        ("1-offered", Register::Takes, CheckOutcome::Approved, TWICE),
        (
            "2-first-question",
            Register::Asks,
            CheckOutcome::Approved,
            &key,
        ),
        ("3-moment", Register::Takes, CheckOutcome::Approved, &moment),
        (
            "4-second-question",
            Register::Takes,
            CheckOutcome::Approved,
            &request,
        ),
        ("5-typed", Register::Typed, CheckOutcome::Approved, TYPED),
        (
            "6-declined-first",
            Register::Declined,
            CheckOutcome::Approved,
            NOT_CONFIRMED,
        ),
        (
            "7-declined-second",
            Register::Takes,
            CheckOutcome::CancelledOrDeclined,
            NOT_CONFIRMED,
        ),
    ];
    for size in [(980., 640.), (1280., 800.)] {
        for (name, register, outcome, line) in steps {
            let mut f = first_at(register, outcome, size);
            let mut _held = None;
            if name == "3-moment" {
                f.w.service.hold_pair(true);
            }
            if name == "4-second-question" {
                _held = Some(races::pause_check(&mut f.w));
            }
            if name != "1-offered" {
                f.press();
            }
            until(&mut f.w.rt, name, |rt| dialog_words(rt, line));
            for _ in 0..3 {
                f.w.rt.frame(0.);
            }
            if ["2-first-question", "3-moment", "4-second-question"].contains(&name) {
                let off = control(&mut f.w.rt, "budget-shared-first");
                let words = if name == "2-first-question" {
                    "Setting up\u{2026}"
                } else {
                    "Apply"
                };
                assert!(
                    off.disabled && off.label.as_deref() == Some(words),
                    "{name}"
                );
            }
            let cut: Vec<_> = dialog_elements(&f.w.rt)
                .into_iter()
                .filter(|e| e.text_cut)
                .map(|e| e.text)
                .collect();
            assert!(cut.is_empty(), "{name} at {size:?} cuts {cut:?}");
            if let Some(out) = &out {
                std::fs::create_dir_all(out).unwrap();
                scenes::capture(&mut f.w.rt, size, out, &format!("limit-{name}-{}", size.0));
            }
        }
    }
}

/// A computer without a key store: the vault keeps its key and signs no limit
/// for all computers, so Apply is never offered here.
#[test]
fn a_key_the_vault_keeps_saves_no_limit() {
    let mut f = first(Register::Takes, CheckOutcome::Approved);
    f.offered();
    f.w.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let store::Opener::Memory(memory, ..) = &keys.opener else {
            panic!("a store in memory")
        };
        memory.have_no_store(true).unwrap();
        keys.test_look();
    });
    until(&mut f.w.rt, "the phone's part", |rt| {
        frame(
            &rt.state,
            Frame::Offline(alfonso_core::wire::consent::ON_YOUR_PHONE, false),
        )
    });
    assert!(!f.left().contains(&REGISTER.to_owned()));
}
