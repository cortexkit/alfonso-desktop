//! A fleet card on this computer's own list, allowed in a window, with the
//! vault, Approvals and this computer's description replaced by recorders.
//!
//! What is checked: when the window draws Allow at all (the vault filed the
//! card for a named Fonso, the vault's home answered over the current
//! connection that it confirms for this computer's member fingerprint F, and M came
//! from this computer's own description on that connection), what one
//! press hands on (one envelope, issued from the app's clock, held for the
//! whole app), that it goes through the window's gate as the card's
//! `ask.answer` Allow, and that the vault gets that one commit and nothing
//! else. What the vault's reply leads to is checked in [`commit_tests`].
//! Decline keeps working wherever Allow is left out.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use alfonso_core::fleet_secret_card;
use alfonso_core::gate::{Gate, Operation, Press};
use alfonso_core::model::Source;
use alfonso_core::wire::consent::{self, AnswerRequest, Answered, Card, Update};
use alfonso_core::wire::vault_approval::Authority;
use alfonso_core::wire::vault_cards::{VaultCard, home};
use rune::{Key, KeyEvent, Mods, Runtime};
use serde_json::{Value, json};
use subc_client_rs::ConnectionState;

use super::Read;
use crate::dialog::one_holder::By;
use crate::panes::ask_dialog::{Dialog, open, send};
use crate::screen_tests::{settle, window_of};
use crate::source::connection::connection_changed;
use crate::source::{VaultHomeReply, VaultReply};
use crate::state::App;

mod choice_tests;
mod commit_tests;
mod day_tests;
mod decline_tests;
mod lost_status_tests;
mod program_input_tests;
mod recovery_tests;
mod sign_in_tests;
mod two_window_tests;
mod under_way_tests;

/// The connection to this computer's daemon the window starts on.
const EPOCH: u64 = 4;
/// M: the machine id the served local recordings name, as this computer's
/// own description reports it.
const M: &str = "22222222222222222222222222222222";
const F: &str = "11111111111111111111111111111111";
/// This computer's inventory fingerprint: 32 hex like M, and never M.
const DEVICE: &str = "33333333333333333333333333333333";
/// The approval key's fingerprint: 64 hex, and never M.
const APPROVAL_KEY: &str = "4444444444444444444444444444444444444444444444444444444444444444";

const V4: &str = "local-desktop-v4-get.json";
const LOCAL_V2: &str = "local-desktop-local-v2-get.json";

/// The operator record a v1.9 recording served: a `consent.get` reply's,
/// or the first of a list's.
fn served(name: &str) -> Value {
    let path = format!(
        "{}/fixtures/secret-use-fleet-statements-v1.9/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    let frame: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let reply = frame["reply"].get("result").unwrap_or(&frame["reply"]);
    reply
        .get("records")
        .map_or_else(|| reply.clone(), |records| records[0].clone())
}

fn card_of(record: &Value) -> Card {
    // A permission card is only ever checked from the bytes it came in.
    let card = match record.get("grant") {
        Some(_) => consent::card_from_bytes(&serde_json::to_vec(record).unwrap()),
        None => consent::card(record),
    }
    .unwrap();
    assert!(card.fleet.is_some() && matches!(card.vault, Some(Ok(_))));
    card
}

/// `secret.home`'s answer: this computer is the vault's explicit fleet
/// home, and its desktop approval confirms for `fingerprint`.
fn fleet_home(fingerprint: &str) -> Vec<u8> {
    format!(
        r#"{{"result":{{"mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{{"mode":"confirm","device_fingerprint":"{fingerprint}"}}}}}}"#
    )
    .into_bytes()
}

/// The card's `ask.answer` operation for `word`, as the gate is told it.
fn answering(id: &str, word: &str) -> Operation {
    Operation {
        kind: "ask.answer",
        target: id.into(),
        choice: word.into(),
    }
}

/// This computer's connection at `epoch`, with M described on it.
fn connected(s: &mut App, epoch: u64, machine: Option<&str>) {
    connection_changed(&mut s.data, ConnectionState::Restored { epoch });
    s.data
        .approval_keys
        .shared_description(machine.map(|machine| (epoch, machine.to_owned())));
}

/// What this computer's approval watch delivers over the connection the
/// app has now: `update`, its fleet cards served over that connection.
fn listed_here(s: &mut App, update: Update) {
    let epoch = s.data.sign_ins_transport_epoch.filter(|epoch| *epoch != 0);
    s.data.approvals.apply_served(None, epoch, update);
}

/// One window with a card open in it, and what it did.
struct Fleet {
    rt: Runtime<App>,
    id: String,
    home_reads: Rc<Cell<usize>>,
    /// What the next home read answers; none leaves it on its way.
    home: Rc<RefCell<Option<Vec<u8>>>>,
    answers: Rc<RefCell<Vec<Arc<AnswerRequest>>>>,
    vault_calls: Rc<Cell<usize>>,
    /// Each call through the vault wire, in order, left on its way until a
    /// test answers it.
    called: Rc<RefCell<Vec<Called>>>,
}

/// One call the vault wire took: the operation, the request as sent, and
/// the way to answer it, none once answered.
struct Called {
    op: alfonso_core::wire::Op,
    body: Value,
    reply: Option<tokio::sync::oneshot::Sender<Result<Vec<u8>, subc_client_rs::CallError>>>,
}

impl Fleet {
    /// Opens `card` on this computer's list, a minute after it was filed,
    /// after `prepare` set up what the app knows of this computer. The
    /// home read answers `home`.
    fn open(card: &Card, home: Option<Vec<u8>>, prepare: impl FnOnce(&mut App) + 'static) -> Self {
        Self::open_in(window_of((1728., 1080.)), card, home, prepare)
    }

    /// As [`Fleet::open`], in the first window of `rt`, with every window's
    /// input gate settled.
    fn open_in(
        mut rt: Runtime<App>,
        card: &Card,
        home: Option<Vec<u8>>,
        prepare: impl FnOnce(&mut App) + 'static,
    ) -> Self {
        let home_reads = Rc::new(Cell::new(0));
        let home = Rc::new(RefCell::new(home));
        let answers = Rc::new(RefCell::new(Vec::<Arc<AnswerRequest>>::new()));
        let vault_calls = Rc::new(Cell::new(0));
        let called = Rc::new(RefCell::new(Vec::<Called>::new()));
        let (reads, next, sent, calls, log) = (
            home_reads.clone(),
            home.clone(),
            answers.clone(),
            vault_calls.clone(),
            called.clone(),
        );
        let card = card.clone();
        let id = card.id.clone();
        rt.update(move |s, _| {
            let at = card.created_at + 60_000;
            s.test_clock = Some(Rc::new(Cell::new(at)));
            s.model.now = at;
            s.model.source = Source::Live;
            let now = crate::gate::now(s);
            for window in s.windows.ids() {
                *s.windows.get_mut(window).gate = Gate::settled(now);
            }
            s.panes.ask_dialog.approval_wire = Some(Box::new(move |request| {
                sent.borrow_mut().push(request.clone());
                None
            }));
            s.panes.ask_dialog.vault_home_read = Some(Box::new(move |serial| {
                reads.set(reads.get() + 1);
                next.borrow().as_ref().map(|body| VaultHomeReply {
                    serial,
                    home: home::decode(body),
                })
            }));
            s.panes.ask_dialog.vault_wire = Some(Rc::new(move |op, body| {
                calls.set(calls.get() + 1);
                let (reply, answer) = tokio::sync::oneshot::channel();
                log.borrow_mut().push(Called {
                    op,
                    body: serde_json::from_slice(&body).unwrap(),
                    reply: Some(reply),
                });
                answer
            }));
            prepare(s);
            // The card comes over this computer's connection, which the
            // window has even when `prepare` described nothing on it.
            if s.data.sign_ins_transport_epoch.is_none() {
                connected(s, EPOCH, None);
            }
            listed_here(s, Update::All(vec![card]));
            s.model.asks = crate::source::model(&s.data, s.model.now).asks;
        });
        settle(&mut rt, 3);
        let mut window = Self {
            rt,
            id,
            home_reads,
            home,
            answers,
            vault_calls,
            called,
        };
        window.reopen();
        window
    }

    /// Opens the card again in the window, as a fresh opening.
    fn reopen(&mut self) {
        let id = self.id.clone();
        self.rt.update(move |s, _| {
            *s.windows.first_mut().dialog = None;
            assert!(open(s, By::Itself(s.windows.first_id()), &id));
        });
        settle(&mut self.rt, 3);
    }

    fn update(&mut self, change: impl FnOnce(&mut App) + 'static) {
        self.rt.update(move |s, _| change(s));
        settle(&mut self.rt, 3);
    }

    /// Presses the number key `digit` once.
    fn press(&mut self, digit: &str) {
        self.rt.key(KeyEvent {
            key: Key::Text(digit.into()),
            mods: Mods::default(),
        });
        settle(&mut self.rt, 3);
    }

    /// Changes the app and presses the card's first option at once, before
    /// the window can draw the change.
    fn press_after(&mut self, change: impl FnOnce(&mut App) + 'static) {
        self.rt.update(move |s, tx| {
            change(s);
            send::option_pressed(s, 0, Press::Direct, tx);
        });
        settle(&mut self.rt, 3);
    }

    fn drawn(&self, key: &str) -> bool {
        self.rt
            .elements()
            .into_iter()
            .any(|node| !node.exiting && node.key.as_deref() == Some(key))
    }

    fn allow_drawn(&self) -> bool {
        self.drawn("option-1")
    }

    fn allow_quiet(&mut self, why: &str) {
        let before = (self.vault_calls.get(), self.answers.borrow().len());
        super::assert_quiet_allow(&mut self.rt, "1", why);
        assert_eq!(
            (self.vault_calls.get(), self.answers.borrow().len()),
            before,
            "{why}: an answer went"
        );
    }

    fn handoffs(&self) -> usize {
        self.rt
            .state
            .panes
            .ask_dialog
            .fleet_attempts
            .handed_on()
            .count()
    }

    /// The bodies of the Declines, and of any ordinary answer, sent to
    /// Approvals. A fleet card's Decline goes out raw, as a vault call does.
    fn sent(&self) -> Vec<Value> {
        self.answers
            .borrow()
            .iter()
            .map(|request| serde_json::from_slice(request.body()).unwrap())
            .chain(
                self.called
                    .borrow()
                    .iter()
                    .filter(|call| {
                        call.op == alfonso_core::wire::Op::ConsentAnswer
                            && call.body["params"]["choiceId"] == "decline"
                    })
                    .map(|call| call.body.clone()),
            )
            .collect()
    }

    /// The words of the one button a card offers whose Allow stopped at the
    /// vault, or after its grant; none when it offers none.
    fn goes_on_with(&self) -> Option<String> {
        let button = crate::panes::ask_dialog::approval_view::VAULT_RETRY;
        self.rt
            .elements()
            .into_iter()
            .find(|node| !node.exiting && node.key.as_deref() == Some(button))
            .and_then(|node| node.label)
    }

    /// Presses that button, which passes the gate as the card's Allow.
    fn go_on(&mut self) {
        let button = crate::panes::ask_dialog::approval_view::VAULT_RETRY;
        // Two clicks at one place in a moment are a double click, which the
        // gate doesn't count.
        self.rt.frame(1.);
        let rect = crate::screen_tests::rect_of(&self.rt, button).expect("the button is drawn");
        crate::gate::take_authorized();
        crate::screen_tests::click(&mut self.rt, rect);
        settle(&mut self.rt, 3);
        assert_eq!(
            crate::gate::take_authorized(),
            [answering(&self.id, fleet_secret_card::ALLOW)],
            "one press, one operation"
        );
    }

    /// The serial of the home read on its way, if one is.
    fn asked(&self) -> Option<u64> {
        match &*self.rt.state.windows.first().dialog {
            Some(Dialog::Ask(opened)) => match opened.vault_home {
                Read::Asked(serial) => Some(serial),
                _ => None,
            },
            _ => None,
        }
    }

    /// Lands the answer to home read `serial`.
    fn home_answers(&mut self, serial: u64, body: &[u8]) {
        let home = home::decode(body);
        self.update(move |s| {
            s.data
                .vault_home_replies
                .push(VaultHomeReply { serial, home })
        });
    }

    /// Declines by its number key, readied and then pressed, and checks
    /// that exactly one more answer went: the card's Decline, with both
    /// fleet features.
    fn declines(&mut self) {
        let before = self.sent().len();
        self.press("2");
        self.press("2");
        let sent = self.sent();
        assert_eq!(sent.len(), before + 1, "one Decline");
        assert_eq!(
            sent[before]["params"],
            json!({
                "choiceId": "decline",
                "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
                "elicitationId": self.id,
            })
        );
    }
}

/// What this computer trusts for a local Allow: the connection at
/// [`EPOCH`] with M described on it.
fn trusted(s: &mut App) {
    connected(s, EPOCH, Some(M));
}

#[test]
fn a_pointer_held_across_a_changed_duration_cannot_issue_the_replacement() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    let center = |w: &Fleet| {
        let [x, y, width, height] =
            w.rt.elements()
                .into_iter()
                .find(|e| !e.exiting && e.key.as_deref() == Some("option-1"))
                .unwrap()
                .rect;
        (x + width / 2., y + height / 2.)
    };
    let (x, y) = center(&w);
    w.rt.pointer_down(x, y);
    w.press("t");
    w.rt.pointer_up(x, y);
    settle(&mut w.rt, 3);
    assert_eq!(w.handoffs(), 0, "old press changed the duration");
    let (x, y) = center(&w);
    w.rt.frame(1.);
    w.rt.pointer_down(x, y);
    w.rt.pointer_up(x, y);
    settle(&mut w.rt, 3);
    assert_eq!(w.handoffs(), 1, "fresh press");
    let (_, issued) =
        w.rt.state
            .panes
            .ask_dialog
            .fleet_attempts
            .handed_on()
            .next()
            .unwrap();
    assert_eq!(
        issued.review().duration(),
        alfonso_core::wire::vault_approval::Duration::Session
    );
    assert_eq!(w.vault_calls.get(), 1, "its one commit");
    assert!(w.sent().is_empty());
}

/// On the served local v4 and local-v2 cards, a trusted Allow is drawn and
/// one press hands on one envelope: the statement's request, F as the
/// approving device, the picked duration and the grant's end worked out
/// from the app's clock at the press, carried by `secret.approve` with the
/// card's id. The gate is told the card's `ask.answer` Allow and nothing
/// else; the vault gets that one commit, Approvals nothing before the
/// vault replies, and a second press does nothing.
#[test]
fn a_trusted_local_allow_hands_one_issued_envelope_to_the_vault_and_nothing_else() {
    let _on = fleet_secret_card::allow_for_tests();
    for (name, keys, duration, span) in [
        (V4, &[][..], "once", 600_000),
        (V4, &["t"][..], "session", 86_400_000),
        ("local-desktop-v4-list.json", &[][..], "once", 600_000),
        (LOCAL_V2, &[][..], "once", 600_000),
        ("local-desktop-local-v2-list.json", &[][..], "once", 600_000),
    ] {
        let card = card_of(&served(name));
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        assert!(w.allow_drawn(), "{name}: Allow drawn");
        assert!(w.drawn("option-2"), "{name}: Decline drawn");
        assert_eq!(w.home_reads.get(), 1, "{name}");
        for key in keys {
            w.press(key);
        }
        crate::gate::take_authorized();
        w.press("1");
        assert_eq!(
            crate::gate::take_authorized(),
            [answering("el_1", fleet_secret_card::ALLOW)],
            "{name}"
        );
        assert_eq!(w.handoffs(), 1, "{name} {duration}");
        let (window, handoff) =
            w.rt.state
                .panes
                .ask_dialog
                .fleet_attempts
                .handed_on()
                .next()
                .unwrap();
        assert!(window == Some(&w.rt.state.windows.first_id()));
        let at = card.created_at + 60_000;
        assert_eq!(handoff.issued_at_ms(), at);
        let envelope = alfonso_core::wire::vault_approval::test_envelope(handoff.envelope_b64url());
        assert_eq!(envelope["device_fingerprint"], F, "{name}");
        assert_eq!(envelope["duration"], duration, "{name}");
        assert_eq!(envelope["issued_at_ms"], at);
        assert_eq!(envelope["grant_expires_at_ms"], at + span);
        assert_eq!(
            envelope["items"][0]["request_id"],
            served(name)["secretUse"]["items"][0]["request_id"]
        );
        assert_eq!(handoff.request().params["card_ref"], "el_1");
        assert!(w.sent().is_empty() && w.vault_calls.get() == 1, "{name}");
        {
            let called = w.called.borrow();
            assert_eq!(called[0].op, alfonso_core::wire::Op::VaultSecretApprove);
            assert_eq!(called[0].body["params"], handoff.request().params);
        }
        w.press("1");
        assert!(crate::gate::take_authorized().is_empty(), "{name}");
        assert_eq!(w.handoffs(), 1, "{name}: no second Allow");
        assert!(w.sent().is_empty() && w.vault_calls.get() == 1);
    }
}

/// With the switch off, the same trusted card draws no Allow, and its first
/// option pressed hands on nothing and asks the gate nothing; its Decline
/// still goes.
#[test]
fn with_the_switch_off_no_allow_is_drawn_or_handed_on() {
    let _off = fleet_secret_card::switched_for_tests(false);
    for name in [V4, LOCAL_V2] {
        let card = card_of(&served(name));
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        assert!(!w.allow_drawn(), "{name}");
        crate::gate::take_authorized();
        w.press("1");
        w.press("1");
        assert!(crate::gate::take_authorized().is_empty(), "{name}");
        assert_eq!(w.handoffs(), 0);
        w.declines();
        // The Decline's answer is the one call: nothing went to the vault.
        assert_eq!((w.vault_calls.get(), w.commits()), (1, 0));
    }
}

/// Only the vault's raw label on this computer's list offers Allow: the
/// label AFT files under, even with the vault's name shown, or none at
/// all, leaves only Decline; the vault's label under another name allows.
#[test]
fn only_the_vaults_raw_label_offers_allow() {
    let _on = fleet_secret_card::allow_for_tests();
    let filed = |label: Option<&str>, name: &str| {
        let mut record = served(V4);
        match label {
            Some(label) => record["requesterLabel"] = json!(label),
            None => {
                record.as_object_mut().unwrap().remove("requesterLabel");
            }
        }
        record["requesterName"] = json!(name);
        card_of(&record)
    };
    for (label, name) in [
        (Some("reserved:aft"), "Credential Vault"),
        (None, "Credential Vault"),
        (Some(""), "Credential Vault"),
    ] {
        let mut w = Fleet::open(&filed(label, name), Some(fleet_home(F)), trusted);
        assert!(!w.allow_drawn(), "{label:?}");
        w.press("1");
        assert_eq!(w.handoffs(), 0, "{label:?}");
        w.declines();
    }
    let mut w = Fleet::open(
        &filed(Some("reserved:claustrum"), "Someone else"),
        Some(fleet_home(F)),
        trusted,
    );
    assert!(w.allow_drawn());
    w.press("1");
    assert_eq!(w.handoffs(), 1);
}

/// Every home answer short of the vault's explicit fleet home confirming for
/// the member leaves Allow out, and Decline working: an older home without the
/// fleet mode, one confirming for another device, approving here off or in
/// a mode vaults no longer have, no desktop approval said, or a refused read.
/// While the read is still on its way, Allow stays in place but takes no press.
#[test]
fn only_a_fleet_home_confirming_for_the_member_draws_allow() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let fleet = |approval: &str| {
        format!(r#"{{"result":{{"mode":"fleet","home":true,"home_member_id":null{approval}}}}}"#)
            .into_bytes()
    };
    for (why, home) in [
        (
            "an older home",
            Some(format!(r#"{{"result":{{"home":true,"home_member_id":null,"desktop_approval":{{"mode":"confirm","device_fingerprint":"{F}"}}}}}}"#).into_bytes()),
        ),
        ("another device", Some(fleet_home(DEVICE))),
        ("machine ID in place of the issuing member", Some(fleet_home(M))),
        (
            "off",
            Some(fleet(r#","desktop_approval":{"mode":"off","device_fingerprint":null}"#)),
        ),
        (
            "development",
            Some(fleet(
                r#","desktop_approval":{"mode":"development","device_fingerprint":"00000000000000000000000000000000"}"#,
            )),
        ),
        ("unsaid", Some(fleet(""))),
        (
            "refused",
            Some(br#"{"error":{"code":"not_found","message":"no"}}"#.to_vec()),
        ),
    ] {
        let mut w = Fleet::open(&card, home, trusted);
        assert!(!w.allow_drawn(), "{why}");
        w.press("1");
        assert_eq!(w.handoffs(), 0, "{why}");
        w.declines();
    }
    let mut w = Fleet::open(&card, None, trusted);
    w.allow_quiet("home still on its way");
    let asked = w.asked().expect("the home read is on its way");
    w.home_answers(asked, br#"{"error":{"code":"not_found","message":"no"}}"#);
    assert!(!w.allow_drawn(), "the read ended without a home");
    w.declines();
}

/// M is this computer's own description on the current connection, never
/// a value of the same shape from elsewhere and never the card's: none
/// yet, this computer's inventory fingerprint or the approval key's in
/// its place, a description from before the current connection, or an M
/// a paired computer also names, never enables Allow. A description still
/// due keeps Allow quiet; a bad or missing answer removes it. Decline works
/// in either case. The actual M enables Allow.
#[test]
fn m_is_this_computers_own_description_on_the_current_connection() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    type Prepare = Box<dyn FnOnce(&mut App)>;
    let cases: [(&str, Prepare, Vec<u8>, bool); 5] = [
        (
            "none yet",
            Box::new(|s| connected(s, EPOCH, None)),
            fleet_home(F),
            true,
        ),
        (
            "the inventory fingerprint",
            Box::new(|s| connected(s, EPOCH, Some(DEVICE))),
            fleet_home(DEVICE),
            false,
        ),
        (
            "the approval key's fingerprint",
            Box::new(|s| connected(s, EPOCH, Some(APPROVAL_KEY))),
            fleet_home(F),
            false,
        ),
        (
            "an earlier connection's",
            Box::new(|s| {
                connected(s, EPOCH, None);
                s.data
                    .approval_keys
                    .shared_description(Some((EPOCH - 1, M.to_owned())));
            }),
            fleet_home(F),
            true,
        ),
        (
            "a paired computer's too",
            Box::new(|s| {
                trusted(s);
                s.data.links.stand_in(&[("vm-fingerprint", M)], []);
            }),
            fleet_home(F),
            false,
        ),
    ];
    for (why, prepare, home, pending) in cases {
        let mut w = Fleet::open(&card, Some(home), prepare);
        if pending {
            w.allow_quiet(why);
        } else {
            assert!(!w.allow_drawn(), "{why}");
            w.press("1");
            assert_eq!(w.handoffs(), 0, "{why}");
        }
        w.declines();
    }
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    assert!(w.allow_drawn());
    w.press("1");
    assert_eq!(w.handoffs(), 1);
}

/// With no Settings page open, a card opened before this computer's
/// description answered is drawn again with Allow when it does, and the
/// press then acts on that review.
#[test]
fn a_card_open_before_the_description_answers_offers_allow_once_it_does() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), |s| connected(s, EPOCH, None));
    w.allow_quiet("description still on its way");
    w.update(|s| {
        s.data
            .approval_keys
            .shared_description(Some((EPOCH, M.to_owned())));
    });
    assert!(w.allow_drawn(), "drawn again with Allow");
    assert_eq!(w.home_reads.get(), 1, "the home is not read again");
    w.press("1");
    assert_eq!(w.handoffs(), 1);

    let mut w = Fleet::open(&card, Some(fleet_home(F)), |s| connected(s, EPOCH, None));
    w.allow_quiet("description still on its way");
    w.update(|s| {
        s.data
            .approval_keys
            .shared_description_answered(EPOCH, None)
    });
    assert!(!w.allow_drawn(), "the description ended without M");
    w.declines();

    let mut w = Fleet::open(&card, Some(fleet_home(DEVICE)), |s| {
        connected(s, EPOCH, None)
    });
    assert!(!w.allow_drawn(), "the home has already refused this member");
    w.declines();
}

/// A new connection to this computer forgets M (its description is cleared
/// as the connection changes) and the home read over the old one: Allow
/// waits quietly and can be pressed only once both M and a home read answered over the
/// new connection, in either order, and the card's watch listed it again
/// over the new connection. A description given for the old connection
/// after the change, and a home answer from a read asked on the old one,
/// count for nothing.
#[test]
fn a_new_connection_needs_m_and_the_home_read_again_on_it() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let next = EPOCH + 1;
    let relisted = |card: &Card| {
        let card = card.clone();
        move |s: &mut App| listed_here(s, Update::All(vec![card]))
    };

    // The home answered on the old connection; M arrives first.
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    assert!(w.allow_drawn());
    *w.home.borrow_mut() = None;
    w.update(move |s| connection_changed(&mut s.data, ConnectionState::Restored { epoch: next }));
    w.update(relisted(&card));
    w.allow_quiet("M and the home went with the connection");
    assert_eq!(
        w.rt.state.data.approval_keys.local_machine(Some(next)),
        None,
        "the description was cleared"
    );
    assert_eq!(
        w.home_reads.get(),
        2,
        "the home is asked again on the new one"
    );
    let asked = w.asked().expect("on its way");
    w.update(|s| {
        s.data
            .approval_keys
            .shared_description(Some((EPOCH, M.to_owned())));
    });
    w.allow_quiet("a description for the old connection");
    w.update(move |s| {
        s.data
            .approval_keys
            .shared_description(Some((next, M.to_owned())));
    });
    w.allow_quiet("M again, but no home answered on the new one");
    w.home_answers(asked, &fleet_home(F));
    assert!(w.allow_drawn(), "both on the new connection");
    w.press("1");
    assert_eq!(w.handoffs(), 1);

    // The home answers on the new connection before M does.
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.update(move |s| connection_changed(&mut s.data, ConnectionState::Restored { epoch: next }));
    w.update(relisted(&card));
    assert_eq!(w.home_reads.get(), 2);
    w.allow_quiet("no M on the new connection yet");
    w.update(move |s| {
        s.data
            .approval_keys
            .shared_description(Some((next, M.to_owned())));
    });
    assert!(w.allow_drawn());

    // A read asked on the old connection answers after the change.
    let mut w = Fleet::open(&card, None, trusted);
    let old = w.asked().expect("on its way");
    w.allow_quiet("the first home read is on its way");
    w.update(move |s| connected(s, next, Some(M)));
    w.update(relisted(&card));
    let new = w.asked().expect("asked again on the new connection");
    assert_ne!(new, old);
    w.home_answers(old, &fleet_home(F));
    w.allow_quiet("the old connection's answer");
    w.home_answers(new, &fleet_home(F));
    assert!(w.allow_drawn());
    assert_eq!(w.handoffs(), 0);

    // The home can't be asked again on the new connection: the answer from
    // the old one never stands in for it, with M described on the new one.
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    assert!(w.allow_drawn());
    w.update(move |s| {
        s.panes.ask_dialog.vault_home_read = None;
        connected(s, next, Some(M));
    });
    w.update(relisted(&card));
    assert_eq!(w.home_reads.get(), 1, "no read went");
    assert!(!w.allow_drawn(), "the old connection's home");
    w.press("1");
    assert_eq!(w.handoffs(), 0);
}

/// A press acts only on the review its row was drawn from. When the card,
/// the connection, the duration or the clock moved since that draw, even
/// when the card was put back as it was, the press issues and hands on
/// nothing. It still spends its own gate operation, unless the card says
/// something else now, which nobody has had in sight: the gate refuses that
/// press. Once the window draws again, a fresh press acts.
#[test]
fn a_press_acts_only_on_the_review_its_row_was_drawn_from() {
    let _on = fleet_secret_card::allow_for_tests();
    let record = served(V4);
    let card = card_of(&record);
    let mut restated = record.clone();
    restated["noAnswer"] = json!("If nobody answers, the key stays unused.");
    let restated = card_of(&restated);
    assert_eq!((restated.id.as_str(), restated.round), ("el_1", card.round));
    let (created, expires) = (card.created_at, card.expires_at.unwrap());
    type Change = Box<dyn Fn(&mut App)>;
    let (put, back) = (restated.clone(), card.clone());
    let changes: [(&str, Change); 6] = [
        (
            "the card changed",
            Box::new(move |s| {
                listed_here(s, Update::All(vec![put.clone()]));
            }),
        ),
        (
            "the card changed and was put back",
            Box::new(move |s| {
                listed_here(s, Update::All(vec![restated.clone()]));
                listed_here(s, Update::All(vec![back.clone()]));
            }),
        ),
        (
            "a new connection with the same M",
            Box::new(|s| connected(s, EPOCH + 1, Some(M))),
        ),
        (
            "the duration",
            Box::new(|s| {
                if let Some(Dialog::Ask(opened)) = &mut *s.windows.first_mut().dialog {
                    opened
                        .vault
                        .cycle_at(opened.taken.vault.as_ref(), s.model.now);
                }
            }),
        ),
        (
            "the deadline passed",
            Box::new(move |s| s.test_clock.as_ref().unwrap().set(expires)),
        ),
        (
            "before the filing",
            Box::new(move |s| s.test_clock.as_ref().unwrap().set(created - 1)),
        ),
    ];
    for (why, change) in changes {
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        assert!(w.allow_drawn(), "{why}");
        crate::gate::take_authorized();
        w.press_after(change);
        let spent = match why {
            "the card changed" => Vec::new(),
            _ => vec![answering("el_1", fleet_secret_card::ALLOW)],
        };
        assert_eq!(
            crate::gate::take_authorized(),
            spent,
            "{why}: what the press spent"
        );
        assert_eq!(w.handoffs(), 0, "{why}");
        assert!(w.sent().is_empty() && w.vault_calls.get() == 0, "{why}");
    }
    // The positive controls: drawn again, a fresh press acts.
    for (why, change) in [
        ("the card changed", 0),
        ("the duration", 1),
        ("the last safe millisecond", 2),
    ] {
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        match change {
            0 => {
                let put = card_of(&{
                    let mut record = record.clone();
                    record["noAnswer"] = json!("If nobody answers, the key stays unused.");
                    record
                });
                w.update(move |s| {
                    listed_here(s, Update::All(vec![put]));
                });
            }
            1 => w.press("t"),
            _ => w.update(move |s| s.test_clock.as_ref().unwrap().set(expires - 1)),
        }
        assert!(w.allow_drawn(), "{why}");
        w.press("1");
        assert_eq!(w.handoffs(), 1, "{why}");
    }
}

/// One filing's Allow is held for the whole app: once one press handed it
/// on, a fresh opening of the same card no longer draws it, and a press
/// there hands on nothing more. A press on an Allow drawn before another
/// press took the filing spends its own operation and hands on nothing.
/// Another filing is its own.
#[test]
fn a_filings_allow_is_handed_on_once_for_the_whole_app() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    assert_eq!(w.handoffs(), 1);
    w.reopen();
    assert!(!w.allow_drawn(), "the filing's Allow is on its way");
    crate::gate::take_authorized();
    w.press("1");
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!(w.handoffs(), 1, "no second Allow for the filing");
    // Drawn while free, then taken by another press before this one.
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    assert!(w.allow_drawn());
    crate::gate::take_authorized();
    w.press_after(|s| {
        let now = s.app_clock_ms();
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("open")
        };
        let handoff = super::fleet_review(s, opened, now)
            .unwrap()
            .issue(now)
            .unwrap();
        let other = s.windows.first_id();
        s.panes
            .ask_dialog
            .fleet_attempts
            .hand_on(other, handoff, now)
            .unwrap();
    });
    assert_eq!(
        crate::gate::take_authorized(),
        [answering("el_1", fleet_secret_card::ALLOW)],
        "the press spent its own operation"
    );
    assert_eq!(w.handoffs(), 1, "only the other press's");
    assert_eq!(w.vault_calls.get(), 0, "this press sent nothing");
    let mut other = served(V4);
    other["elicitationId"] = json!("el_7");
    let other = card_of(&other);
    w.id = other.id.clone();
    w.update(move |s| {
        listed_here(s, Update::Changed(Box::new(other)));
        s.model.asks = crate::source::model(&s.data, s.model.now).asks;
    });
    w.reopen();
    w.press("1");
    assert_eq!(w.handoffs(), 2, "another filing");
    assert!(
        w.sent().is_empty() && w.vault_calls.get() == 1,
        "its own commit"
    );
}

/// The legacy vault card that `fleet` replaced under the same id and
/// round.
fn legacy_under(fleet: &Card) -> Card {
    let frame: Value = serde_json::from_str(include_str!(
        "../../../../fixtures/desktop-dev-cards-v1/secret-use-list.json"
    ))
    .unwrap();
    let mut legacy = consent::card(&frame["reply"]["result"]["records"][0]).unwrap();
    assert!(legacy.fleet.is_none());
    legacy.id.clone_from(&fleet.id);
    assert_eq!(legacy.round, fleet.round);
    legacy
}

/// Starts an Allow of `legacy` as the vault answer kept for its id and
/// round does, and returns the request it would send.
fn keep_legacy_grant(s: &mut App, legacy: &Card) -> alfonso_core::wire::vault_answer::VaultAnswer {
    use alfonso_core::panes::ask_dialog::approval::grants::VaultSelection;
    let Some(Ok(VaultCard::SecretUse { items })) = &legacy.vault else {
        panic!("a legacy secret-use card")
    };
    let selection = VaultSelection {
        choice: "allow".into(),
        included: items.iter().map(|item| item.request_id.clone()).collect(),
        duration: items[0].decoded.durations.first().copied(),
    };
    s.panes
        .ask_dialog
        .vault_answers
        .begin(
            legacy,
            selection,
            legacy.created_at,
            &Authority::Confirm(F.into()),
        )
        .unwrap()
}

/// A fleet card listed under the id and round a legacy vault grant was
/// kept for takes none of that grant: whether it is still on its way or
/// its outcome was lost, the fleet card's Decline is drawn and goes once,
/// with no stopped note, retry or wait from the legacy grant, and the
/// legacy grant's late reply neither settles nor speaks for it. The
/// legacy filing put back keeps its kept grant as before.
#[test]
fn a_fleet_card_takes_nothing_from_a_legacy_grant_under_its_id_and_round() {
    use alfonso_core::wire::vault_answer::Stopped;
    let fleet = card_of(&served(V4));
    let legacy = legacy_under(&fleet);
    for lost in [false, true] {
        let kept = Rc::new(RefCell::new(None));
        let (keep, old) = (kept.clone(), legacy.clone());
        let mut w = Fleet::open(&fleet, Some(fleet_home(F)), move |s| {
            let answer = keep_legacy_grant(s, &old);
            if lost {
                s.panes.ask_dialog.vault_answers.finish(
                    answer,
                    &Err(Stopped::Unconfirmed),
                    old.created_at,
                );
            } else {
                *keep.borrow_mut() = Some(answer);
            }
        });
        let shown = if lost { "a lost outcome" } else { "on its way" };
        assert!(w.drawn("option-2"), "{shown}: Decline drawn");
        for legacy_key in [
            "vault-stopped",
            "approval-status",
            crate::panes::ask_dialog::approval_view::VAULT_RETRY,
        ] {
            assert!(!w.drawn(legacy_key), "{shown}: {legacy_key}");
        }
        w.declines();
        if let Some(answer) = kept.borrow_mut().take() {
            w.update(move |s| {
                s.data
                    .vault_replies
                    .push(VaultReply::Returned(Box::new(answer), Ok(Answered::Taken)));
            });
            assert!(w.rt.state.data.approvals.cards.contains_key("el_1"));
            assert!(
                matches!(&*w.rt.state.windows.first().dialog, Some(Dialog::Ask(_))),
                "{shown}: the legacy reply closed the fleet card"
            );
        }
        assert_eq!(w.sent().len(), 1, "{shown}: only the one Decline");
        // The Decline's answer is the one call: nothing went to the vault.
        assert_eq!((w.vault_calls.get(), w.commits()), (1, 0));
    }
    // The legacy filing listed again keeps what was kept for it: its lost
    // outcome still hides its Decline and offers its retry.
    let old = legacy.clone();
    let w = Fleet::open(&legacy, Some(fleet_home(F)), move |s| {
        let answer = keep_legacy_grant(s, &old);
        s.panes
            .ask_dialog
            .vault_answers
            .finish(answer, &Err(Stopped::Unconfirmed), old.created_at);
    });
    assert!(w.drawn(crate::panes::ask_dialog::approval_view::VAULT_RETRY));
    assert!(
        !w.drawn("option-2"),
        "the legacy card's Decline stays hidden"
    );
}

/// Presses `index` once, as `how` reached it, in the window's own turn.
fn pressed_as(w: &mut Fleet, index: usize, how: Press) {
    w.rt.update(move |s, tx| send::option_pressed(s, index, how, tx));
    settle(&mut w.rt, 3);
}

/// Once a press reaches the option handler, whatever kind of press it was, it
/// goes through the window's gate: one on Allow hands on one commit once the
/// person confirms an assistive press to the computer, and
/// on Decline the first readies it, the next has the computer ask, and the
/// answer sends it. A held key's repeat acts on nothing and asks the gate
/// nothing. With fleet cards switched off, no Allow is drawn and a press hands
/// nothing on.
#[test]
fn an_assistive_press_acts_through_the_gate_and_a_repeat_does_nothing() {
    let card = card_of(&served(V4));
    for on in [true, false] {
        let _set = fleet_secret_card::switched_for_tests(on);
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        crate::gate::take_authorized();
        pressed_as(&mut w, 0, Press::Refused);
        assert!(crate::gate::take_authorized().is_empty(), "a repeat");
        assert_eq!(w.handoffs(), 0);
        use crate::source::screen_reader::played;
        w.rt.update(|s, _| {
            *s.data.link = alfonso_core::wire::Link::Connected {
                modules: 4,
                ready: 4,
            };
        });
        played::begin_on_its_link(&mut w.rt);
        pressed_as(&mut w, 0, Press::Assistive);
        assert_eq!(w.handoffs(), 0, "before the person confirmed it");
        assert!(crate::gate::take_authorized().is_empty());
        assert_eq!(played::questions(&w.rt).len(), usize::from(on));
        if on {
            played::answer(&mut w.rt, true);
        }
        let authorized = crate::gate::take_authorized();
        if on {
            assert_eq!(authorized, [answering("el_1", fleet_secret_card::ALLOW)]);
        } else {
            assert!(authorized.is_empty(), "no Allow is drawn to press");
        }
        assert_eq!(
            (w.handoffs(), w.commits()),
            (usize::from(on), usize::from(on))
        );
        assert!(w.sent().is_empty());
    }
    let mut w = Fleet::open(&card, None, |_| {});
    crate::gate::take_authorized();
    pressed_as(&mut w, 1, Press::Refused);
    pressed_as(&mut w, 1, Press::Refused);
    assert!(w.sent().is_empty() && crate::gate::take_authorized().is_empty());
    // The first press readies it, and at the second the computer asks the
    // person. Their answer sends exactly this Decline, with no third press.
    use crate::source::screen_reader::played;
    w.rt.update(|s, _| {
        *s.data.link = alfonso_core::wire::Link::Connected {
            modules: 4,
            ready: 4,
        }
    });
    played::begin_on_its_link(&mut w.rt);
    for asked in [0, 1] {
        pressed_as(&mut w, 1, Press::Assistive);
        assert_eq!(played::questions(&w.rt).len(), asked);
        assert!(w.sent().is_empty());
        assert!(crate::gate::take_authorized().is_empty());
    }
    assert_eq!(played::questions(&w.rt), ["Decline a request"]);
    played::answer(&mut w.rt, true);
    assert_eq!(w.sent().len(), 1);
    assert_eq!(
        crate::gate::take_authorized(),
        [answering("el_1", fleet_secret_card::DECLINE)]
    );
}

/// A Decline drawn before another press took the filing's Allow spends its
/// own gate operation, sends nothing and leaves that Allow on its way. Once
/// that Allow is let go, as a commit proved never sent is, the spent press
/// can't act again: only a fresh press on what is drawn then sends the one
/// Decline.
#[test]
fn a_decline_competing_with_an_allow_on_its_way_starts_nothing() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("2");
    crate::gate::take_authorized();
    w.rt.update(|s, tx| {
        let now = s.app_clock_ms();
        let Some(Dialog::Ask(opened)) = &*s.windows.first().dialog else {
            panic!("open")
        };
        let handoff = super::fleet_review(s, opened, now)
            .unwrap()
            .issue(now)
            .unwrap();
        let other = s.windows.first_id();
        s.panes
            .ask_dialog
            .fleet_attempts
            .hand_on(other, handoff, now)
            .unwrap();
        send::option_pressed(s, 1, Press::Direct, tx);
    });
    settle(&mut w.rt, 3);
    assert_eq!(
        crate::gate::take_authorized(),
        [answering("el_1", fleet_secret_card::DECLINE)],
        "its own operation"
    );
    assert!(w.sent().is_empty() && w.vault_calls.get() == 0);
    assert_eq!(w.handoffs(), 1, "the other press's Allow, untouched");
    assert!(!w.decline_drawn());
    let key = {
        let (_, handoff) =
            w.rt.state
                .panes
                .ask_dialog
                .fleet_attempts
                .handed_on()
                .next()
                .unwrap();
        handoff.review().key()
    };
    w.update(move |s| s.panes.ask_dialog.fleet_attempts.release(&key));
    assert!(w.sent().is_empty(), "nothing acted on the spent press");
    assert!(w.decline_drawn());
    w.declines();
}
