//! What stops an Allow of a fleet card between its press and its answer:
//! this desktop's key, its pairing with Test VM or the link replaced, or
//! Test VM read again and saying it no longer takes the key. Nothing is
//! sent then, and the card is free for a fresh press. A key withdrawn
//! only on Test VM's side, which nothing here was told of, stops nothing:
//! Approvals there may refuse the answer or record it, and neither says
//! what its vault did.

use alfonso_core::wire::conn::PairedError;

use super::*;

/// What becomes different once Allow was pressed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Change {
    /// The key store shows another approval key.
    Key,
    /// Test VM's status names another pairing.
    Pairing,
    /// Another link to Test VM.
    Link,
    /// Test VM's status says the computer that vouched for the key lost its
    /// right.
    Lost,
    /// Test VM's status says it holds no key.
    Removed,
}

/// When it does, relative to this computer's check of the person.
#[derive(Clone, Copy, Debug, PartialEq)]
enum When {
    /// While the check is open.
    Checking,
    /// After the person approved it and the key signed, and before the
    /// window took the signature.
    Checked,
}

/// Another desktop's keys, as a look at the key store would show them.
fn other_keys() -> (Keys, store::Opener) {
    let memory = MemoryStore::default();
    let opened = memory.open(KeyForm::P256, GuardKind::BiometryOrPassword);
    opened.make_approval_if_absent(&store::slot()).unwrap();
    opened.make_deposit_if_absent(&store::slot()).unwrap();
    let opener = store::Opener::Memory(memory, KeyForm::P256, GuardKind::BiometryOrPassword);
    let (keys, _) = store::look(&store::Store::default(), &opener);
    (keys, opener)
}

impl Filed {
    /// The recorded card open with Allow offered by Test VM's own answer,
    /// and this computer's check held open.
    fn ready() -> (Self, Check) {
        let mut f = Self::v4(|key| registered(key, |_| {}));
        let check = f.check();
        f.open(CARD);
        f.allow_drawn("Allow offered");
        assert_eq!(f.status_reads(), 2, "the link's read and the card's");
        (f, check)
    }

    /// The keys the store here holds, as a look at it shows them.
    fn keys_here(&self) -> Keys {
        let keys = &self.state().data.approval_keys;
        store::look(&keys.store, &keys.opener).0
    }

    fn look_shows(&mut self, keys: Keys) {
        self.rt.update(move |s, _| {
            s.data.approval_keys.looked_at(keys, Some(false));
        });
    }

    fn linked_to(&mut self, computer: &Arc<Recorder>) {
        let link = computer.link();
        self.rt.update(move |s, _| {
            s.data
                .links
                .stand_in_entries(&[(F, Some(M))], [(F.to_owned(), Some(link))]);
        });
    }

    /// Beside the watches the app keeps open, Test VM was asked only for its
    /// approvals, their answers and what it holds of this desktop: never a
    /// vault, for a grant or for anything else.
    fn no_vault_asked(&self, what: &str) {
        for asked in self.vm.asked() {
            assert!(
                (asked.watch && !asked.method.starts_with("secret."))
                    || [LIST, STATUS, ANSWER].contains(&asked.method.as_str()),
                "{what}: asked {}",
                asked.method
            );
        }
    }
}

/// This desktop's key, its pairing with Test VM or the link replaced, or a
/// revocation Test VM's status tells of, during this computer's check of the
/// person or once it was approved and signed: nothing is sent. Once the
/// first state is back the press before stays spent, and the card takes
/// one fresh press.
#[test]
fn what_changes_before_the_answer_goes_sends_nothing_and_frees_the_filing() {
    let _on = allow_for_tests();
    for change in [
        Change::Key,
        Change::Pairing,
        Change::Link,
        Change::Lost,
        Change::Removed,
    ] {
        for when in [When::Checking, When::Checked] {
            let what = format!("{change:?} while {when:?}");
            let (mut f, check) = Filed::ready();
            let ours = f.keys_here();
            f.press_allow(&check);
            let status = match change {
                Change::Pairing => Some(registered(&f.key, |reply| {
                    reply["pairing_id"] = json!("0f1e2d3c-4b5a-6978-8796-a5b4c3d2e1f0:8");
                })),
                Change::Lost => Some(lost(&f.key)),
                Change::Removed => Some(none_for(TEST_DEVICE_FINGERPRINT)),
                Change::Key | Change::Link => None,
            };
            // The read that tells of it goes out first, so its answer can
            // land just when this case has it.
            let told = status.map(|status| {
                f.status_is(&status);
                let release = f.vm.pause_reply(STATUS);
                f.want_a_read();
                let vm = f.vm.clone();
                f.until("the later read sent", |_| status_reads(&vm) == 3);
                release
            });
            let other = Recorder::new();
            if when == When::Checked {
                let before = f.arrivals.load(Ordering::SeqCst);
                check.answer(CheckOutcome::Approved);
                f.queued_after(before, "the signature");
            }
            match change {
                Change::Key => f.look_shows(other_keys().0),
                Change::Link => f.linked_to(&other),
                Change::Pairing | Change::Lost | Change::Removed => {
                    let before = f.arrivals.load(Ordering::SeqCst);
                    told.unwrap().send(()).unwrap();
                    f.queued_after(before, "the later read's answer");
                }
            }
            if when == When::Checking {
                f.idle();
                check.answer(CheckOutcome::Approved);
            }
            f.idle();
            f.idle();
            assert!(answers(&f.vm).is_empty(), "{what}: an Allow went");
            assert!(answers(&other).is_empty(), "{what}: an Allow went");
            assert_eq!(check.asked(), 1, "{what}: the person was asked again");

            // Everything as it was: only a fresh press goes, once.
            match change {
                Change::Key => f.look_shows(ours),
                Change::Link => {
                    let again = f.vm.next_live_events(WATCH);
                    again.send(bytes(&json!({"type": "reread"}))).unwrap();
                    let vm = f.vm.clone();
                    f.linked_to(&vm);
                    f.watch = Some(again);
                    f.idle();
                    f.rt.update(|s, _| *s.windows.first_mut().dialog = None);
                    f.open(CARD);
                }
                Change::Pairing | Change::Lost | Change::Removed => {
                    f.status_is(&registered(&f.key, |_| {}));
                    f.read_again();
                }
            }
            f.allow_drawn(&format!("{what}: Allow offered afresh"));
            assert!(answers(&f.vm).is_empty(), "{what}: the first press went");
            f.allows_once(&check, "the fresh Allow sent");
            assert_eq!(check.asked(), 2, "{what}");
            f.no_vault_asked(&what);
        }
    }
}

/// The key store's approval key was replaced and nothing here has looked
/// since: the check of the person approves and the new key signs, but the
/// signature isn't of the key the card was reviewed with, so nothing is
/// sent. With the first key back in the store, a fresh press goes once.
#[test]
fn a_key_replaced_unseen_in_the_store_signs_nothing_that_goes() {
    let _on = allow_for_tests();
    let (mut f, check) = Filed::ready();
    let mut ours = None;
    let (_, opener) = other_keys();
    f.rt.update(|s, _| {
        let keys = &mut s.data.approval_keys;
        let mut replaced = store::Store::default();
        replaced.check_in_memory = keys.store.check_in_memory.clone();
        ours = Some((
            std::mem::replace(&mut keys.store, replaced),
            std::mem::replace(&mut keys.opener, opener),
        ));
    });
    f.press_allow(&check);
    check.answer(CheckOutcome::Approved);
    f.idle();
    f.idle();
    assert!(answers(&f.vm).is_empty(), "another key's signature went");
    f.rt.update(move |s, _| {
        let keys = &mut s.data.approval_keys;
        (keys.store, keys.opener) = ours.unwrap();
    });
    f.allow_drawn("Allow offered afresh");
    f.allows_once(&check, "the fresh Allow sent");
    assert_eq!(check.asked(), 2);
    f.no_vault_asked("an unseen key");
}

/// Test VM, read again while Allow is drawn, says the key was lost. The
/// Allow drawn before is gone from the card, and a press of it as it was
/// drawn spends only an operation of its own, asks the person nothing and
/// sends nothing, even once the key counts again; a press of the Allow
/// drawn then goes once.
#[test]
fn a_revocation_seen_before_the_press_leaves_the_drawn_allow_powerless() {
    let _on = allow_for_tests();
    let (mut f, check) = Filed::ready();
    let which = f.first();
    let drawn = ask_dialog::test_paired_allow_drawn(f.state(), which).unwrap();
    f.status_is(&lost(&f.key));
    f.read_again();
    f.until("the not-allowed words", |rt| {
        super::drawn(rt, &words::not_allowed(TEST_VM, HERE))
    });
    assert!(rect_of(&f.rt, "option-1").is_none(), "Allow still drawn");
    for what in ["while it is lost", "once it counts again"] {
        let stale = drawn.clone();
        f.rt.update(move |s, _| {
            ask_dialog::test_press_paired_allow(s, which, stale, alfonso_core::gate::Press::Direct);
        });
        f.idle();
        spent_without_digest(&crate::gate::take_authorized(), what);
        assert_eq!(check.asked(), 0, "{what}");
        assert!(answers(&f.vm).is_empty(), "{what}");
        f.status_is(&registered(&f.key, |_| {}));
        f.read_again();
        f.allow_drawn("Allow offered afresh");
    }
    f.allows_once(&check, "the fresh Allow sent");
}

/// A press that sends nothing never leaves the card as if it hadn't been
/// pressed: the review says why, and Allow is there again.
#[test]
fn a_check_that_gives_no_signature_says_why_and_offers_allow_again() {
    use alfonso_core::panes::approval_key as words;
    let _on = allow_for_tests();
    let mut f = Filed::v4(|key| registered(key, |_| {}));
    let check = f.check();
    f.open(CARD);
    f.allow_drawn("Allow offered");
    for (outcome, why) in [
        (CheckOutcome::Unavailable, words::CANT_CONFIRM_NOW),
        (CheckOutcome::CancelledOrDeclined, words::DECLINED_APPROVAL),
    ] {
        f.press_allow(&check);
        check.answer(outcome);
        f.until(why, |rt| drawn(rt, why));
        f.allow_drawn("Allow offered again");
    }
    assert!(answers(&f.vm).is_empty());
    f.allows_once(&check, "a press after both");
}

/// Test VM's approvals watch is lost over the same link while the person is
/// checked, cleanly or refused, and then lists the very same card again.
/// The signature sends nothing: the delivery it was reviewed on is gone. A
/// status read sent before the loss, answered after it, counts for nothing
/// of the card listed since; the read that follows does, and only a fresh
/// press then goes, once.
#[test]
fn a_watch_lost_during_the_check_sends_nothing_even_once_it_lists_the_card_again() {
    let _on = allow_for_tests();
    for refused in [false, true] {
        let what = if refused { "refused" } else { "ended" };
        let (mut f, ()) = Filed::start(vec![v4(CARD)], |key, vm| {
            vm.reply(STATUS, registered(key, |_| {}));
            if refused {
                vm.end_watch(
                    WATCH,
                    Err(PairedError::Refused {
                        code: "elicitation_operator_required".into(),
                        message: "not shared".into(),
                        detail: None,
                    }),
                );
            }
        });
        let check = f.check();
        f.open(CARD);
        f.allow_drawn("Allow offered");
        f.press_allow(&check);
        let release = f.vm.pause_reply(STATUS);
        f.want_a_read();
        let vm = f.vm.clone();
        f.until("a read sent before the loss", |_| status_reads(&vm) == 3);
        let served = |rt: &Runtime<App>| {
            let served = rt.state.data.approvals.fleet_paired_served(CARD);
            served.map(alfonso_core::fleet_secret_card::paired::Served::observation)
        };
        let before = served(&f.rt);
        let again = f.vm.next_live_events(WATCH);
        drop(f.watch.take());
        f.until("the delivery retired with its watch", |rt| {
            served(rt).is_none()
        });
        assert!(
            f.state().data.approvals.cards.contains_key(CARD),
            "{what}: the card is still shown"
        );
        again.send(bytes(&json!({"type": "reread"}))).unwrap();
        f.until("the card listed again over the same link", |rt| {
            served(rt) > before
        });
        f.watch = Some(again);
        f.status_is(&lost(&f.key));
        check.answer(CheckOutcome::Approved);
        f.idle();
        assert!(answers(&f.vm).is_empty(), "{what}: an Allow went");

        release.send(()).unwrap();
        let not_allowed = words::not_allowed(TEST_VM, HERE);
        let which = f.first();
        let deadline = Instant::now() + Duration::from_secs(10);
        while !f.drawn(&not_allowed) {
            f.rt.frame(0.);
            assert!(
                !f.allow_offered(which),
                "{what}: Allow offered on a read from before the loss"
            );
            assert!(Instant::now() < deadline, "{what}: never read again");
            std::thread::sleep(Duration::from_millis(5));
        }
        f.idle();
        assert_eq!(f.status_reads(), 4, "{what}: one read after the listing");
        assert!(answers(&f.vm).is_empty(), "{what}: an Allow went");
        f.status_is(&registered(&f.key, |_| {}));
        f.read_again();
        f.allow_drawn("Allow offered afresh");
        f.allows_once(&check, "the fresh Allow sent");
        assert_eq!(check.asked(), 2, "{what}");
        f.no_vault_asked(what);
    }
}

/// Test VM's vault stopped taking the key after Allow was offered, and
/// nothing told this desktop: the press is checked, signed and sent.
/// Approvals there refuses it as invalid. The card says so and stays; Allow
/// is spent, nothing asks Test VM's vault or its key status, and nothing is
/// sent again. Only once Test VM's watch shows the card waiting again may
/// its one Decline go.
#[test]
fn a_revocation_only_there_that_refuses_the_answer_spends_allow_and_asks_nothing() {
    let _on = allow_for_tests();
    let (mut f, check) = Filed::ready();
    f.status_is(&lost(&f.key));
    let refusal: Value = serde_json::from_str(include_str!(
        "../../../../../fixtures/secret-use-fleet-statements-v1.9/v4-unsigned-answer.json"
    ))
    .unwrap();
    f.vm.replace_reply_when(ANSWER, json!({}), &bytes(&refusal["reply"]));
    let lists = f.vm.answered(LIST);
    f.allows_once(&check, "the signed Allow sent");
    f.until("the refusal said", |rt| {
        super::drawn(rt, "The answer was not taken.")
    });
    for _ in 0..2 {
        assert!(!f.allow_offered(f.first()), "Allow offered again");
        assert!(rect_of(&f.rt, "option-2").is_none(), "Decline offered");
        f.number_key("1");
        f.number_key("2");
    }
    assert_eq!(answers(&f.vm).len(), 1, "something was sent again");
    assert_eq!(f.status_reads(), 2, "the key's status read for it");
    assert_eq!(f.vm.answered(LIST), lists, "the list read back");
    f.no_vault_asked("refused");
    let shown = json!({"type": "changed", "card": v4(CARD), "cursor": 1});
    f.watch.as_ref().unwrap().send(bytes(&shown)).unwrap();
    f.until("Decline offered", |rt| rect_of(rt, "option-2").is_some());
    f.press(1);
    let vm = f.vm.clone();
    f.until("the one Decline sent", |_| answers(&vm).len() == 2);
    f.idle();
    assert_eq!(
        answers(&f.vm)[1],
        json!({
            "choiceId": "decline",
            "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
            "elicitationId": CARD,
        })
    );
    assert_eq!((check.asked(), f.status_reads()), (1, 2));
}

/// The same, and Approvals there records the answer: its receipt names this
/// very answer, so the review ends as any answered card's does. Nothing
/// asks Test VM's vault, its key status or its list what came of it, and
/// nothing is sent again.
#[test]
fn a_revocation_only_there_that_records_the_answer_ends_the_review_and_asks_nothing() {
    use base64::Engine as _;
    use base64::engine::general_purpose::URL_SAFE_NO_PAD;
    use sha2::{Digest as _, Sha256};

    let _on = allow_for_tests();
    let (mut f, check) = Filed::ready();
    f.status_is(&lost(&f.key));
    // Made from what was sent, in the shape Approvals recorded for a paired
    // Desktop's Allow; the recording itself names another device.
    f.rt.update(|s, _| {
        s.data.approval_keys.test_fleet_answer(|sent| {
            let mut record = v4(CARD);
            let envelope = URL_SAFE_NO_PAD
                .decode(sent["envelope_b64url"].as_str().unwrap())
                .unwrap();
            record["state"] = json!("answered");
            record["answeredAtMs"] = json!(AT);
            record["answeredChoiceId"] = json!("allow");
            record["answeredDevice"] = json!(TEST_DEVICE_FINGERPRINT);
            record["secretUseAnswer"] = json!({
                "decision": "allow",
                "duration": "once",
                "envelope_b64url": sent["envelope_b64url"],
                "envelope_sha256": hex::encode(Sha256::digest(&envelope)),
                "items": [{
                    "decision": "allow",
                    "request_id": record["secretUse"]["items"][0]["request_id"],
                }],
                "signature_b64url": sent["signature_b64url"],
            });
            bytes(&json!({
                "result": {"alreadyAnswered": false, "elicitation": record, "ok": true},
            }))
        });
    });
    let lists = f.vm.answered(LIST);
    f.allows_once(&check, "the signed Allow sent");
    f.until("the review ended", |rt| {
        !rt.state.data.approvals.cards.contains_key(CARD)
            && rt.state.windows.first().dialog.is_none()
    });
    f.idle();
    f.idle();
    assert_eq!(answers(&f.vm).len(), 1, "something was sent again");
    assert_eq!(check.asked(), 1);
    assert_eq!(f.status_reads(), 2, "the key's status read for it");
    assert_eq!(f.vm.answered(LIST), lists, "the list read back");
    f.no_vault_asked("recorded");
}
