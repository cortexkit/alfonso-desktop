//! From a card whose computer holds no approval key for this desktop to
//! what that card may do once set-up is done, on the one card Test VM
//! listed: the Set up approvals step stands where Allow would, its press
//! starts the set-up every paired card shares, and only a status read sent
//! after the set-up's last change says whether Allow may follow. This
//! computer's Connected Devices is the test itself: it takes the
//! registration a press planned before the app sends it, and answers for it.
//! Set-up and Allow share one place on the card, so each test of a press
//! that crosses from one to the other also shows a fresh press that acts.

use alfonso_core::approval_registration::{Action, Busy, Failure, Ticket};
use alfonso_core::gate::Press;
use alfonso_core::wire::paired_approval::PairingFacts;
use alfonso_core::wire::paired_approval::registration::{ConfirmReply, RegisteredFacts};
use rune::accesskit;

use super::*;

/// The registration of this desktop's keys with Test VM's vault, which
/// set-up sends after this computer's Connected Devices registered them.
const REGISTER: &str = "secret.phone_keys_register";

impl Filed {
    /// Test VM listing the recorded v4 card under each of `ids`, holding no
    /// key for this desktop, and card [`CARD`] open with its set-up step
    /// drawn.
    fn without_a_key(ids: &[&str]) -> Self {
        Self::without_a_key_as(Named::default(), ids)
    }

    /// The same, in the window `named`.
    fn without_a_key_as(named: Named, ids: &[&str]) -> Self {
        let records = ids.iter().map(|id| v4(id)).collect();
        let (mut f, ()) = Self::start_as(named, records, |_, vm| {
            vm.reply(STATUS, none_for(TEST_DEVICE_FINGERPRINT))
                .reply(REGISTER, br#"{"result":{"status":"stored"}}"#.to_vec())
                .events("callosum.presence_watch", Vec::new());
        });
        f.open(CARD);
        f.step_drawn("the set-up step");
        assert_eq!(f.status_reads(), 2, "the link's read and the card's");
        f
    }

    /// Waits for the set-up step drawn in the first window, and forgets
    /// what the gate passed before.
    fn step_drawn(&mut self, what: &str) {
        self.until(what, |rt| {
            ask_dialog::test_set_up_drawn(&rt.state, rt.state.windows.first_id()).is_some()
        });
        self.idle();
        let _ = crate::gate::take_authorized();
    }

    /// Runs `press` and takes the registration it planned with this
    /// computer's Connected Devices before the app sends it; none when it
    /// planned nothing. From then on the app goes on as while that
    /// registration is out.
    fn starting(&mut self, press: impl FnOnce(&mut Self)) -> Option<Ticket> {
        self.rt
            .update(|s, _| s.data.approval_keys.manual_replies = true);
        press(self);
        let mut taken = None;
        self.rt.update(|s, _| {
            let keys = &mut s.data.approval_keys;
            taken = keys.test_take_action();
            assert!(keys.test_take_action().is_none(), "a second step planned");
            keys.manual_replies = false;
        });
        taken.map(|action| match action {
            Action::Confirm(ticket, _) => ticket,
            _ => panic!("set-up registers with this computer's Connected Devices first"),
        })
    }

    /// Presses the set-up step twice by pointer, which starts one set-up
    /// through the gate, and nothing else.
    fn set_up(&mut self) -> Ticket {
        let _ = crate::gate::take_authorized();
        let ticket = self.starting(|f| f.press(0)).expect("a set-up started");
        self.spent_set_up_alone("two clicks");
        ticket
    }

    /// The gate passed one set-up operation and nothing else.
    fn spent_set_up_alone(&self, what: &str) {
        let spent = crate::gate::take_authorized();
        assert_eq!(
            spent
                .iter()
                .map(|operation| operation.kind)
                .collect::<Vec<_>>(),
            ["approval_key.setup"],
            "{what}: {spent:?}"
        );
    }

    /// This computer's Connected Devices registered this desktop's key with
    /// Test VM, as it answers the registration `ticket`.
    fn registered_here(&mut self, ticket: &Ticket) {
        let facts = RegisteredFacts {
            pairing: PairingFacts {
                computer: static_key(),
                device_fingerprint: TEST_DEVICE_FINGERPRINT.into(),
                pairing_id: PAIRING.into(),
            },
            approval_key_fingerprint: self.key.clone(),
        };
        self.rt.update(move |s, _| {
            s.data
                .approval_keys
                .test_confirmed(ticket, Ok(ConfirmReply::Registered(facts)))
        });
    }

    /// No set-up is planned or under way for Test VM, and the gate passed
    /// nothing.
    fn nothing_started(&self, what: &str) {
        let keys = &self.state().data.approval_keys;
        assert_eq!(keys.registration.busy(F), None, "{what}: a set-up started");
        let planned = keys.test_planned();
        assert!(!planned.contains(&"confirm"), "{what}: {planned:?}");
        let spent = crate::gate::take_authorized();
        assert!(spent.is_empty(), "{what}: {spent:?}");
        assert!(answers(&self.vm).is_empty(), "{what}: an answer went");
    }

    /// Presses Tab until the control drawn as `key` has the keyboard.
    fn tab_to(&mut self, key: &str) {
        for _ in 0..20 {
            let focused = self.rt.elements().into_iter().any(|element| {
                !element.exiting && element.focused && element.key.as_deref() == Some(key)
            });
            if focused {
                return;
            }
            self.rt.key(KeyEvent {
                key: Key::Tab,
                mods: Mods::default(),
            });
            self.idle();
        }
        panic!("Tab never reached {key}");
    }

    /// Presses the control in Allow's place once in the way `how` names.
    fn press_once(&mut self, how: &str) {
        match how {
            "number key" => self.rt.key(KeyEvent {
                key: Key::Text("1".into()),
                mods: Mods::default(),
            }),
            "Return" => {
                self.tab_to("option-1");
                self.rt.key(KeyEvent {
                    key: Key::Enter,
                    mods: Mods::default(),
                });
            }
            "pointer" => self.click("option-1"),
            "held pointer" => {
                self.hold("option-1");
                self.rt.frame(0.6);
                self.let_go_over("option-1");
            }
            "assistive" => assert!(
                self.rt
                    .accessibility_action("option-1", accesskit::Action::Click, None),
                "a screen reader's press"
            ),
            _ => unreachable!("{how}"),
        }
        self.idle();
    }

    /// Which watch delivery served card `id`.
    fn delivery(&self, id: &str) -> Option<u64> {
        let served = self.state().data.approvals.fleet_paired_served(id)?;
        Some(served.observation())
    }
}

const WAYS: [&str; 5] = [
    "number key",
    "Return",
    "pointer",
    "held pointer",
    "assistive",
];

/// Set-up is pressed on a card; two more of Test VM's cards are shown in
/// two more windows while this computer's Connected Devices has the
/// registration. Nothing is asked of Test VM meanwhile. Once it is
/// registered here and with Test VM's vault, one status read goes there,
/// after the last change, and answers for every card: Allow for a key that
/// counted when the cards were filed, the reason line for one that counts
/// since later, and Connected Devices' own words for one that was lost.
/// The card is never listed again, set-up answers nothing and offers no
/// Allow, and only a fresh press of the Allow drawn after it sends one.
#[test]
fn set_up_from_a_card_leads_to_what_the_one_read_after_it_says() {
    let _on = allow_for_tests();
    for outcome in ["eligible", "early", "lost"] {
        let mut f = Filed::without_a_key(&[CARD, "el_2", "el_3"]);
        let served = f.delivery(CARD);
        let check = f.check();
        let ticket = f.set_up();
        let reply = match outcome {
            "eligible" => registered(&f.key, |_| {}),
            "early" => registered(&f.key, |reply| reply["fleet_since_ms"] = json!(FILED + 1)),
            _ => lost(&f.key),
        };
        f.status_is(&reply);
        let second = f.open_in("second-fleet-window", "el_2");
        let third = f.open_in("third-fleet-window", "el_3");
        f.idle();
        assert_eq!(f.status_reads(), 2, "{outcome}: a read during the set-up");
        assert!(f.drawn(words::SETTING_UP), "{outcome}");
        let windows = [f.first(), second, third];
        assert!(
            windows.iter().all(|which| !f.allow_offered(*which)),
            "{outcome}: Allow offered during the set-up"
        );
        f.number_key("1");
        assert!(
            crate::gate::take_authorized().is_empty(),
            "{outcome}: a press during the set-up passed the gate"
        );

        f.registered_here(&ticket);
        let vm = f.vm.clone();
        f.until("the read after the set-up answered", |_| {
            vm.answered(STATUS) == 3
        });
        f.idle();
        assert_eq!(f.status_reads(), 3, "{outcome}: one read for every card");
        let asked = f.vm.asked();
        let at = |method: &str| asked.iter().rposition(|asked| asked.method == method);
        assert!(at(STATUS) > at(REGISTER), "{outcome}: read before a change");
        assert_eq!(
            asked.iter().filter(|asked| asked.write).count(),
            1,
            "{outcome}: set-up changes Test VM's vault once"
        );
        assert_eq!(f.delivery(CARD), served, "{outcome}: listed again");
        assert!(
            crate::gate::take_authorized().is_empty(),
            "{outcome}: something passed the gate on its own"
        );
        assert_eq!(check.asked(), 0, "{outcome}: the person was asked");
        assert!(!f.drawn(words::SET_UP_APPROVALS), "{outcome}");
        assert_eq!(
            windows.map(|which| f.allow_offered(which)),
            [outcome == "eligible"; 3],
            "{outcome}"
        );
        assert_eq!(
            f.drawn(&words::filed_before_ready(TEST_VM)),
            outcome == "early",
            "{outcome}"
        );
        assert_eq!(
            f.drawn(&words::not_allowed(TEST_VM, HERE)),
            outcome == "lost",
            "{outcome}"
        );
        if outcome == "eligible" {
            f.allows_once(&check, "the fresh Allow sent");
        } else {
            f.declines_unsigned();
            assert_eq!(check.asked(), 0, "{outcome}");
        }
    }
}

/// A status read of Test VM is out when set-up is pressed. It answers after
/// this desktop's key was registered, and says the key counts: it was sent
/// before the change, so it offers no Allow in any window, at any frame.
/// The one read sent after it says the key was lost, and that is what every
/// card shows.
#[test]
fn a_read_out_when_set_up_was_pressed_counts_for_nothing_after_it() {
    let _on = allow_for_tests();
    let mut f = Filed::without_a_key(&[CARD, "el_2"]);
    f.status_is(&registered(&f.key, |_| {}));
    let release = f.vm.pause_reply(STATUS);
    let second = f.open_in("second-fleet-window", "el_2");
    let vm = f.vm.clone();
    f.until("the second card's read sent", |_| status_reads(&vm) == 3);
    let ticket = f.set_up();
    f.status_is(&lost(&f.key));
    f.registered_here(&ticket);
    f.until("the key registered with Test VM's vault", |_| {
        vm.answered(REGISTER) == 1
    });
    f.idle();
    assert_eq!(f.status_reads(), 3, "a read beside the one that is out");
    release.send(()).unwrap();
    let first = f.first();
    let not_allowed = words::not_allowed(TEST_VM, HERE);
    let deadline = Instant::now() + Duration::from_secs(10);
    while !f.drawn(&not_allowed) {
        f.rt.frame(0.);
        assert!(
            !f.allow_offered(first) && !f.allow_offered(second),
            "Allow offered on a read sent before the set-up"
        );
        assert!(Instant::now() < deadline, "never saw the later answer");
        std::thread::sleep(Duration::from_millis(5));
    }
    f.idle();
    assert_eq!(f.status_reads(), 4, "one read after the set-up");
    assert!(!f.allow_offered(first) && !f.allow_offered(second));
    f.declines_unsigned();
}

/// A set-up this computer's Connected Devices couldn't start leaves the
/// card as it was: one fresh read finds no key there, the step stands again
/// and a fresh press of it starts another set-up. Nothing answered the
/// card.
#[test]
fn a_set_up_that_never_went_leaves_the_step_to_press_again() {
    let _on = allow_for_tests();
    let mut f = Filed::without_a_key(&[CARD]);
    let ticket = f.set_up();
    f.rt.update(move |s, _| {
        s.data
            .approval_keys
            .test_confirmed(&ticket, Err(Failure::Unreachable))
    });
    let vm = f.vm.clone();
    f.until("the read after the set-up answered", |_| {
        vm.answered(STATUS) == 3
    });
    f.step_drawn("the set-up step again");
    assert_eq!(f.status_reads(), 3);
    assert!(!f.allow_offered(f.first()));
    f.nothing_started("after a set-up that never went");
    f.set_up();
    assert!(answers(&f.vm).is_empty());
}

/// Every way of pressing the step goes through the window's gate: the first
/// press only readies it and the second starts one set-up, spending set-up's
/// own operation and asking nothing of Test VM. Only a screen reader's press
/// has the computer ask the person first. A key's
/// repeat starts nothing.
#[test]
fn every_way_of_pressing_the_set_up_step_goes_through_the_gate_once() {
    let _on = allow_for_tests();
    for how in WAYS {
        let mut f = Filed::without_a_key(&[CARD]);
        let check = f.check();
        assert!(
            f.starting(|f| f.press_once(how)).is_none(),
            "{how}: one press started a set-up"
        );
        f.nothing_started(how);
        if how == "assistive" {
            // The computer asks the person at the second press. After their
            // answer the step is readied and pressed again.
            crate::source::screen_reader::played::person_agrees(&mut f.rt);
            for _ in 0..2 {
                assert!(f.starting(|f| f.press_once(how)).is_none(), "{how}");
                f.nothing_started(how);
            }
        }
        assert!(
            f.starting(|f| f.press_once(how)).is_some(),
            "{how}: no set-up started"
        );
        f.spent_set_up_alone(how);
        assert_eq!(check.asked(), 0, "{how}: the person was asked");
        assert!(answers(&f.vm).is_empty(), "{how}: an answer went");
        assert!(!f.allow_offered(f.first()), "{how}");
    }
    let mut f = Filed::without_a_key(&[CARD]);
    let which = f.first();
    let drawn = ask_dialog::test_set_up_drawn(f.state(), which).unwrap();
    let repeat = f.starting(|f| {
        f.rt.update(move |s, _| ask_dialog::test_press_set_up(s, which, drawn, Press::Refused));
    });
    assert!(repeat.is_none(), "a key's repeat started a set-up");
    f.nothing_started("a key's repeat");
}

/// Every way of pressing the Allow that Test VM's own answer to a status
/// read offers goes through the gate once: one operation naming one
/// envelope, one check of the person, one signed answer to Test VM.
#[test]
fn every_way_of_pressing_the_allow_a_status_read_offers_goes_through_the_gate_once() {
    let _on = allow_for_tests();
    for how in WAYS {
        let mut f = Filed::v4(|key| registered(key, |_| {}));
        let check = f.check();
        f.open(CARD);
        f.allow_drawn("Allow offered");
        f.press_once(how);
        f.until("the check of the person", |_| check.asked() == 1);
        check.answer(CheckOutcome::Approved);
        let vm = f.vm.clone();
        f.until("the signed Allow sent", |_| !answers(&vm).is_empty());
        f.idle();
        let sent = answers(&f.vm);
        assert_eq!(sent.len(), 1, "{how}: {sent:?}");
        assert_eq!(sent[0]["choiceId"], "allow", "{how}");
        let spent = crate::gate::take_authorized();
        assert!(
            spent.len() == 1
                && spent[0].kind == "fleet_secret_card.allow"
                && spent[0].choice.starts_with("64:"),
            "{how}: {spent:?}"
        );
        assert_eq!((check.asked(), f.status_reads()), (1, 2), "{how}");
    }
}

/// The set-up step readied by a first press, and the same with the second
/// press held down on it, while Test VM is read again and now holds the
/// key: the step becomes Allow in the same place. Letting go over Allow
/// does nothing, and nothing was readied for it: no set-up starts, no
/// check of the person is asked and nothing is sent. A fresh press of Allow
/// then acts as its own, once, and starts no set-up.
#[test]
fn a_readied_or_held_set_up_step_that_becomes_allow_does_neither() {
    let _on = allow_for_tests();
    for held in [false, true] {
        let what = if held { "held" } else { "readied" };
        let mut f = Filed::without_a_key(&[CARD]);
        let check = f.check();
        f.click("option-1");
        if held {
            f.hold("option-1");
        }
        f.status_is(&registered(&f.key, |_| {}));
        f.read_again();
        f.until("Allow in the step's place", |rt| {
            ask_dialog::test_paired_allow_drawn(&rt.state, rt.state.windows.first_id()).is_some()
        });
        if held {
            f.let_go_over("option-1");
        }
        f.idle();
        f.nothing_started(what);
        assert_eq!(check.asked(), 0, "{what}: the person was asked");
        assert!(f.allow_offered(f.first()), "{what}: Allow gone");
        f.allows_once(&check, "the fresh Allow sent");
        assert_eq!(f.state().data.approval_keys.registration.busy(F), None);
        assert_eq!(check.asked(), 1, "{what}");
    }
}

/// The pointer is held down on Allow while Test VM is read again and holds
/// no key any more: Allow becomes the set-up step in the same place.
/// Letting go over it does nothing, and a press of the Allow drawn before
/// spends only an operation of its own, naming no envelope. Neither starts
/// a set-up, asks the person or sends anything. A fresh press then only
/// readies the step, and the one after starts one set-up.
#[test]
fn a_held_allow_that_becomes_the_set_up_step_does_neither() {
    let _on = allow_for_tests();
    let mut f = Filed::v4(|key| registered(key, |_| {}));
    let check = f.check();
    f.open(CARD);
    f.allow_drawn("Allow offered");
    let which = f.first();
    let drawn = ask_dialog::test_paired_allow_drawn(f.state(), which).unwrap();
    f.hold("option-1");
    f.status_is(&none_for(TEST_DEVICE_FINGERPRINT));
    f.read_again();
    f.until("the set-up step in Allow's place", |rt| {
        ask_dialog::test_set_up_drawn(&rt.state, rt.state.windows.first_id()).is_some()
    });
    f.let_go_over("option-1");
    f.nothing_started("letting go");
    f.rt.update(move |s, _| {
        ask_dialog::test_press_paired_allow(s, which, drawn, Press::Direct);
    });
    f.idle();
    spent_without_digest(&crate::gate::take_authorized(), "the Allow drawn before");
    f.nothing_started("the Allow drawn before");
    assert_eq!(check.asked(), 0);
    assert!(
        f.starting(|f| f.click("option-1")).is_none(),
        "the first press started a set-up"
    );
    f.nothing_started("the first press");
    assert!(
        f.starting(|f| f.click("option-1")).is_some(),
        "no set-up started"
    );
    f.spent_set_up_alone("the second press");
    assert!(answers(&f.vm).is_empty());
}

/// What a set-up step was drawn from changes, and then the very same step
/// is drawn again: Test VM held a key for a while and holds none again, or
/// its approvals watch was lost over the same link and lists the same card
/// again. A press of the step drawn before starts nothing and spends
/// nothing at the gate. A press of the one drawn now starts one set-up.
#[test]
fn a_set_up_step_drawn_before_what_it_rests_on_changed_and_came_back_starts_nothing() {
    let _on = allow_for_tests();
    for changed in ["the answer", "the listing"] {
        let mut f = Filed::without_a_key(&[CARD]);
        let which = f.first();
        let before = ask_dialog::test_set_up_drawn(f.state(), which).unwrap();
        let reads = f.status_reads();
        if changed == "the answer" {
            f.status_is(&registered(&f.key, |_| {}));
            f.read_again();
            f.allow_drawn("Allow offered for a while");
            f.status_is(&none_for(TEST_DEVICE_FINGERPRINT));
            f.read_again();
        } else {
            let served = f.delivery(CARD);
            let again = f.vm.next_live_events(WATCH);
            again.send(bytes(&json!({"type": "reread"}))).unwrap();
            drop(f.watch.take());
            f.until("the card listed again over the same link", |rt| {
                rt.state
                    .data
                    .approvals
                    .fleet_paired_served(CARD)
                    .is_some_and(|now| Some(now.observation()) > served)
            });
            f.watch = Some(again);
            let vm = f.vm.clone();
            f.until("the card listed again read about", |_| {
                vm.answered(STATUS) > reads
            });
        }
        f.step_drawn("the set-up step again");
        let stale = f.starting(|f| {
            f.rt.update(move |s, _| {
                ask_dialog::test_press_set_up(s, which, before, Press::Direct);
            });
            f.idle();
        });
        assert!(
            stale.is_none(),
            "{changed}: a step drawn before it changed started a set-up"
        );
        f.nothing_started(changed);
        let now = ask_dialog::test_set_up_drawn(f.state(), which).unwrap();
        let fresh = f.starting(|f| {
            f.rt.update(move |s, _| ask_dialog::test_press_set_up(s, which, now, Press::Direct));
        });
        assert!(fresh.is_some(), "{changed}: the step drawn now did nothing");
        f.spent_set_up_alone(changed);
        assert!(answers(&f.vm).is_empty(), "{changed}");
    }
}

/// The card's one Decline is its own while the step stands and while the
/// set-up it started is out: pressed then, it goes to Test VM once,
/// unsigned. The set-up ends with a key that counts, and still offers no
/// Allow of the card that was declined.
#[test]
fn a_decline_goes_unsigned_while_set_up_is_out_and_no_allow_follows_it() {
    let _on = allow_for_tests();
    let mut f = Filed::without_a_key(&[CARD]);
    let check = f.check();
    let ticket = f.set_up();
    assert_eq!(
        f.state().data.approval_keys.registration.busy(F),
        Some(Busy::SettingUp)
    );
    f.declines_unsigned();
    f.status_is(&registered(&f.key, |_| {}));
    f.registered_here(&ticket);
    let vm = f.vm.clone();
    f.until("the read after the set-up answered", |_| {
        vm.answered(STATUS) == 3
    });
    f.idle();
    assert!(!f.allow_offered(f.first()), "Allow offered after a Decline");
    f.number_key("1");
    f.number_key("2");
    assert_eq!(answers(&f.vm).len(), 1, "something more was sent");
    assert_eq!(check.asked(), 0);
}

/// The app learns what to call Test VM after a first press readied the
/// step: the card's words say the name, the step stays readied, and the
/// second press starts one set-up.
#[test]
fn a_name_learned_while_the_set_up_step_is_readied_changes_only_the_words() {
    let _on = allow_for_tests();
    let unnamed = Named {
        there: "",
        ..Named::default()
    };
    let mut f = Filed::without_a_key_as(unnamed, &[CARD]);
    let on = |name: &str| format!("This computer isn\u{2019}t set up to approve on {name}.");
    assert!(f.drawn(&on("another computer")));
    f.click("option-1");
    f.called(TEST_VM);
    assert!(f.drawn(&on(TEST_VM)) && !f.drawn("another computer"));
    f.nothing_started("the name");
    assert!(
        f.starting(|f| f.click("option-1")).is_some(),
        "the name took the first press away"
    );
    f.spent_set_up_alone("the second press");
}

/// This computer has no key store, so no set-up here can give Test VM a key
/// that signs for it: the card offers neither set-up nor Allow, says where to
/// answer and keeps Decline.
#[test]
fn without_a_key_store_the_card_leaves_allow_to_the_phone() {
    let _on = allow_for_tests();
    let mut f = Filed::without_a_key(&[CARD]);
    f.rt.update(|s, _| {
        let keys = Keys {
            approval: Slot::Blocked(KeyFailure::NoStore),
            deposit: Slot::Blocked(KeyFailure::NoStore),
        };
        s.data.approval_keys.looked_at(keys, None);
    });
    let phone = alfonso_core::wire::consent::ON_YOUR_PHONE;
    f.until("where to answer", |rt| drawn(rt, phone));
    f.idle();
    let window = f.state().windows.first_id();
    assert!(ask_dialog::test_set_up_drawn(f.state(), window).is_none());
    assert!(
        rect_of(&f.rt, "option-1").is_none(),
        "nothing in Allow's place"
    );
    assert!(rect_of(&f.rt, "option-2").is_some(), "Decline stays");
    f.number_key("1");
    f.nothing_started("a press where Allow was");
}
