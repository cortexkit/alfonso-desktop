//! Every kind of card on this computer's own list, answered with each key it
//! can have: the one in the system's store, where this app has the person
//! checked, and the Credential Vault's, on a computer without a store, where
//! the vault asks and signs. Whichever it is, one press asks once, gives one
//! signature and sends one answer.
//!
//! With `ALFONSO_GRANT_STATE_PICTURES` naming a folder, each state only the
//! vault's key has is also written there as a picture.

use alfonso_core::panes::approval_key::{CANT_CONFIRM_NOW, vault_kept::NO_PASSWORD};
use alfonso_core::wire::consent::ON_YOUR_PHONE;
use tokio::sync::oneshot;

use super::super::super::super::automation::{connection, really_filed, two_keys_really_filed};
use super::super::super::super::scenes::shoot;
use super::super::super::super::served::{apply_list, closes};
use super::service::{GRANT, HOLDS, SIGN, refused};
use super::*;
use crate::source::approval_key::card_demand::integration::flow_keys::{FILER, MACHINE};
use crate::source::approval_key::grant::Setup;

const NOTE: &str = "permission-setup-note";
const SIZE: (u32, u32) = (1200, 900);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Key {
    /// In the system's own store.
    System,
    /// The Credential Vault keeps it: there is no store here.
    Vault,
    /// The same, after the person set up a store.
    VaultBesideAStore,
    /// There is no store here and the vault answers this app nothing.
    Neither,
}

impl Key {
    fn vault(self) -> bool {
        matches!(self, Self::Vault | Self::VaultBesideAStore)
    }
}

const BOTH: [Key; 3] = [Key::System, Key::Vault, Key::VaultBesideAStore];

/// A window with a card of this computer's own list open.
struct Card {
    key: Key,
    prompt: Prompt,
    w: Window,
    service: Service,
    /// The registered key.
    signer: String,
    /// The vault's question, open until the test answers it.
    question: Option<oneshot::Sender<Say>>,
    _runtime: tokio::runtime::Runtime,
}

impl Card {
    fn open(key: Key, record: &Value) -> Self {
        let mut w = input::window();
        let runtime = daemon_runtime();
        let (memory, opener) = reset_store(&mut w, key != Key::System);
        if matches!(key, Key::Vault | Key::Neither) {
            memory.have_no_store(true).unwrap();
            w.rt.update(|s, _| s.data.approval_keys.test_look());
        }
        let prompt = prompt(&mut w);
        let service = Service::install(&mut w, &runtime, vec![record.clone()]);
        w.linked();
        let signer = match key {
            Key::System => fingerprint(&opener),
            _ => service.vault_keeps_key(key.vault()),
        };
        if key == Key::System {
            service.register(Some(signer.clone()));
        }
        if key == Key::Neither {
            for _ in 0..8 {
                service.says(
                    HOLDS,
                    Say::Refusal(json!({
                        "code": "not_found", "message": "no such call",
                    })),
                );
            }
        }
        // An automation's card names the computer it runs on in both ways.
        w.rt.update(|s, _| {
            let inventory = &mut s.data.computers.inventory;
            inventory.as_mut().unwrap().fingerprint = Some(FILER.into());
            let epoch = s.data.sign_ins_transport_epoch.unwrap();
            s.data
                .approval_keys
                .shared_description(Some((epoch, MACHINE.into())));
        });
        w.until("this computer’s own route", |s| {
            let target = keys(s).here_target.as_ref();
            target.is_some_and(|target| target.computer == FILER)
        });
        let mut id = String::new();
        w.rt.update(|s, _| id = list_reply(s, None, &list_of(record)));
        w.open(&id);
        settle_gate(&mut w);
        Self {
            key,
            prompt,
            w,
            service,
            signer,
            question: None,
            _runtime: runtime,
        }
    }

    /// The same, once both answers are offered.
    fn offered(key: Key, record: &Value) -> Self {
        let mut card = Self::open(key, record);
        card.both();
        card.rest();
        assert_eq!(status(&card.w), None, "{key:?}: two answers need no words");
        assert!(element(&card.w, NOTE).is_none(), "{key:?}");
        let _ = crate::gate::take_authorized();
        card.service.forget_calls();
        card
    }

    #[track_caller]
    fn both(&mut self) {
        self.w.until("both answers", |s| {
            drawn(s).is_some_and(|drawn| drawn.allow.is_some() && drawn.decline.is_some())
        });
    }

    fn rest(&mut self) {
        for _ in 0..30 {
            self.w.rt.frame(0.);
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// How many times the person was asked, by this app or by the vault.
    fn asked(&self) -> usize {
        self.prompt.asked() + self.service.count(SIGN)
    }

    /// Presses Allow and waits until the person is asked.
    #[track_caller]
    fn allow(&mut self) {
        let before = self.asked();
        self.w.rt.frame(1.);
        if self.key.vault() {
            self.question = Some(self.service.holds(SIGN));
        }
        crate::screen_tests::read_card(&mut self.w.rt);
        press(&mut self.w, ALLOW);
        let (prompt, service) = (&self.prompt, &self.service);
        self.w.until("the person asked", |_| {
            prompt.asked() + service.count(SIGN) == before + 1
        });
        self.w.rt.frame(0.);
    }

    fn says_yes(&mut self) {
        match self.question.take() {
            Some(question) => drop(question.send(Say::Usual)),
            None => self.prompt.answer(CheckOutcome::Approved),
        }
    }

    fn says_no(&mut self) {
        match self.question.take() {
            Some(question) => {
                let no = refused("permanent", "operator_declined");
                drop(question.send(Say::Body(no)));
            }
            None => self.prompt.answer(CheckOutcome::CancelledOrDeclined),
        }
    }

    /// The vault answers its open question with `say`, whatever the person
    /// did.
    fn vault_says(&mut self, say: Say) {
        let question = self.question.take().expect("the vault asks");
        drop(question.send(say));
    }

    /// Nothing went to the vault to grant, nor to Approvals.
    #[track_caller]
    fn sent_nothing(&self, what: &str) {
        for op in [GRANT, ANSWER] {
            assert_eq!(self.service.count(op), 0, "{:?}, {what}: {op}", self.key);
        }
    }

    fn declines(&mut self) {
        self.w.rt.frame(1.);
        press(&mut self.w, DECLINE);
        closes(&mut self.w, "the declined card closes");
    }
}

fn five_records() -> Value {
    super::super::super::super::bundle::recorded()
}

/// One permission, five of them, two saved keys of an automation, and a key
/// and a connection of one, which the vault grants before Approvals hears.
#[test]
fn one_press_asks_once_signs_once_and_answers_once_with_either_key() {
    for key in BOTH {
        for (name, record, grants, choice) in [
            ("one permission", card(ID), false, "approve"),
            ("five permissions", five_records(), false, "approve"),
            ("two saved keys", two_keys_really_filed(), false, "approve"),
            ("a key and a connection", really_filed(), true, "approve"),
        ] {
            let what = format!("{key:?}, {name}");
            let mut c = Card::offered(key, &record);
            c.allow();
            assert_eq!(c.asked(), 1, "{what}");
            let waits = drawn(c.w.state()).and_then(|drawn| drawn.status);
            assert!(
                matches!(waits, Some(Status::Waiting | Status::Verifying)),
                "{what}: {waits:?}"
            );
            c.sent_nothing(&what);
            c.says_yes();
            closes(&mut c.w, &what);
            c.rest();
            assert_eq!(c.asked(), 1, "{what}: asked once");
            assert_eq!(c.service.count(SIGN), usize::from(key.vault()), "{what}");
            assert_eq!(c.prompt.asked(), usize::from(!key.vault()), "{what}");
            let calls = c.service.calls();
            let sent: Vec<_> = calls
                .iter()
                .filter(|op| [SIGN, GRANT, ANSWER].contains(&op.as_str()))
                .collect();
            let mut expected = vec![ANSWER];
            if grants {
                expected.insert(0, GRANT);
            }
            if key.vault() {
                expected.insert(0, SIGN);
            }
            assert_eq!(sent, expected, "{what}");
            let answer = &c.service.params(ANSWER)[0];
            assert_eq!(answer["choiceId"], choice, "{what}");
            let signed = [&answer["grantSignature"], &answer["grantListSignature"]];
            let signed = signed.into_iter().find(|one| one.is_object());
            let signed = signed.unwrap_or_else(|| panic!("{what}: unsigned {answer}"));
            assert_eq!(signed["signer"], c.signer.as_str(), "{what}");
            if grants {
                let vault = &c.service.params(GRANT)[0];
                assert_eq!(vault["signature_b64url"], signed["signature_b64url"]);
                assert_eq!(vault["digests"], signed["digests"], "{what}");
            }
            assert_eq!(crate::gate::take_authorized().len(), 1, "{what}: one press");
        }
    }
}

/// A system's store that works leads to no call for the vault's key at all.
#[test]
fn the_systems_key_makes_no_call_to_the_vaults() {
    let mut c = Card::open(Key::System, &card(ID));
    c.both();
    c.allow();
    c.says_yes();
    closes(&mut c.w, "answered");
    let calls = c.service.every_call();
    assert!(
        !calls.iter().any(|op| op.starts_with("approver.")),
        "{calls:?}"
    );
}

#[test]
fn saying_no_sends_nothing_and_a_new_press_asks_afresh_with_either_key() {
    for key in BOTH {
        for record in [card(ID), really_filed()] {
            let mut c = Card::offered(key, &record);
            c.allow();
            c.says_no();
            c.both();
            c.rest();
            assert!(status(&c.w).is_some(), "{key:?}: says nothing was sent");
            c.sent_nothing("declined");
            assert_eq!(c.asked(), 1, "{key:?}: never asked again by itself");
            c.allow();
            c.says_yes();
            closes(&mut c.w, "the second press");
            assert_eq!((c.asked(), c.service.count(ANSWER)), (2, 1), "{key:?}");
        }
    }
}

/// Whatever ends the review while the question stands ends the answer: a
/// signature that comes later is dropped.
#[test]
fn a_signature_that_comes_too_late_is_never_sent_with_either_key() {
    type Does = fn(&mut Card);
    let ways: [(&str, Does); 4] = [
        ("closed", |c| c.w.close()),
        ("covered", |c| c.w.cover()),
        ("the link lost", |c| c.service.drops(&mut c.w)),
        ("the card changed", |c| {
            let vectors: Value = serde_json::from_str(include_str!(
                "../../../../../../../../../fixtures/grant-card-v2.3/cases.json"
            ))
            .unwrap();
            let mut other = vectors["cases"][0]["get"]["reply"]["result"].clone();
            other["elicitationId"] = json!(ID);
            c.w.rt.update(|s, _| {
                apply_list(s, None, &list_of(&other));
            });
        }),
    ];
    for key in BOTH {
        for (way, does) in ways {
            let mut c = Card::offered(key, &card(ID));
            c.allow();
            does(&mut c);
            c.w.rt.frame(0.);
            c.says_yes();
            c.rest();
            c.sent_nothing(way);
            assert_eq!(c.asked(), 1, "{key:?}, {way}");
        }
    }
}

/// Decline needs no key, asks nobody and works where neither key does.
#[test]
fn decline_needs_no_key_at_all() {
    for key in [
        Key::System,
        Key::Vault,
        Key::VaultBesideAStore,
        Key::Neither,
    ] {
        for record in [card(ID), really_filed()] {
            let mut c = Card::open(key, &record);
            c.w.until("Decline", |s| {
                drawn(s).is_some_and(|drawn| drawn.decline.is_some())
            });
            c.rest();
            c.service.forget_calls();
            c.declines();
            assert_eq!(c.asked(), 0, "{key:?}");
            let answers = c.service.params(ANSWER);
            assert_eq!(answers.len(), 1, "{key:?}");
            assert_eq!(answers[0]["choiceId"], "decline", "{key:?}");
        }
    }
}

/// Connections alone are the vault's own question on every computer: no key
/// signs them, so they are allowed even where there is none.
#[test]
fn connections_alone_are_allowed_whatever_key_there_is() {
    for key in [Key::System, Key::Vault, Key::Neither] {
        let mut c = Card::offered(key, &connection());
        c.w.rt.frame(1.);
        crate::screen_tests::read_card(&mut c.w.rt);
        press(&mut c.w, ALLOW);
        closes(&mut c.w, "the accepted answer");
        assert_eq!(c.asked(), 0, "{key:?}: no signature");
        assert_eq!(c.service.count(GRANT), 1, "{key:?}");
        assert_eq!(c.service.count(ANSWER), 1, "{key:?}");
    }
}

/// No store here and a vault that keeps no key for this app: the card says
/// so, offers the phone and Decline, and makes no key and no signature.
#[test]
fn a_computer_with_neither_key_says_so_and_offers_the_phone() {
    for (name, record) in [("permission", card(ID)), ("automation", really_filed())] {
        let mut c = Card::open(Key::Neither, &record);
        c.w.until("why not here", |s| {
            matches!(setup(s), Some(Setup::CheckAgain(_)))
        });
        c.rest();
        let note = element(&c.w, NOTE).and_then(|note| note.label);
        assert_eq!(
            note.as_deref(),
            Some(
                "Warning: This computer can\u{2019}t ask you to verify it\u{2019}s you yet. Answer this on your phone."
            ),
            "{name}"
        );
        assert!(element(&c.w, ALLOW).is_none() && element(&c.w, DECLINE).is_some());
        shoot(&mut c.w, &mut None, SIZE, &format!("neither-{name}"));
        assert_eq!(
            c.service.count(SIGN) + c.service.count("approver.key_create"),
            0
        );
        c.sent_nothing(name);
    }
}

/// The vault or the service was updated meanwhile: Check again on the card
/// asks the vault once more, and the card offers what it can now.
#[test]
fn check_again_finds_a_vault_that_serves_by_now() {
    let mut c = Card::open(Key::Neither, &card(ID));
    c.w.until("why not here", |s| {
        matches!(setup(s), Some(Setup::CheckAgain(_)))
    });
    c.rest();
    c.service.scripts_nothing(HOLDS);
    c.service.forget_calls();
    press_setup(&mut c.w, Some(RowAction::CheckAgain));
    c.w.until("the set-up", |s| matches!(setup(s), Some(Setup::Offer(_))));
    assert_eq!(c.service.count(HOLDS), 1);
}

/// The vault keeps no key for a paired computer's requests.
#[test]
fn a_paired_computers_card_is_left_to_the_phone_without_a_store() {
    let mut w = input::window();
    let (memory, _) = reset_store(&mut w, true);
    memory.have_no_store(true).unwrap();
    w.rt.update(|s, _| s.data.approval_keys.test_look());
    let there = recorder();
    there.reply(PAIRED, off());
    w.rt.update(|s, _| links(s, &there, None));
    w.until("the paired computer", |s| settled(s, A));
    w.list(Some(A), &[ID]);
    w.open(ID);
    w.until("where to answer", |s| setup(s) == Some(Setup::Phone));
    settle_gate(&mut w);
    let note = element(&w, NOTE).and_then(|note| note.label);
    assert_eq!(note.as_deref(), Some(ON_YOUR_PHONE));
    assert!(element(&w, ALLOW).is_none() && element(&w, SET_UP).is_none());
    assert!(element(&w, DECLINE).is_some());
    shoot(&mut w, &mut None, SIZE, "paired-without-a-store");
    assert!(writes(&there).is_empty());
}

/// Each refusal of the vault leads to its own words, sends nothing and is
/// followed by no second question. Where another try can help, Allow is
/// there again; a text the vault doesn't sign is left to the phone.
#[test]
fn each_refusal_of_the_vault_is_said_in_its_own_words() {
    for (code, class, words, again) in [
        (
            "operator_presence_unavailable",
            "transient",
            CANT_CONFIRM_NOW,
            true,
        ),
        ("store_error", "transient", CANT_CONFIRM_NOW, true),
        ("account_password_missing", "permanent", NO_PASSWORD, true),
        ("text_not_signable", "permanent", ON_YOUR_PHONE, false),
        ("something_new", "permanent", Status::NotSent.words(), true),
    ] {
        let mut c = Card::offered(Key::Vault, &card(ID));
        c.allow();
        c.vault_says(Say::Body(refused(class, code)));
        c.w.until(code, |s| {
            drawn(s).is_some_and(|drawn| {
                drawn.status.is_some_and(|status| status.words() == words)
                    && drawn.decline.is_some()
            })
        });
        c.rest();
        assert_eq!(status(&c.w).as_deref(), Some(words), "{code}");
        assert_eq!(element(&c.w, ALLOW).is_some(), again, "{code}");
        shoot(&mut c.w, &mut None, SIZE, &format!("vault-{code}"));
        c.sent_nothing(code);
        assert_eq!(c.asked(), 1, "{code}: never asked again by itself");
        if again {
            c.allow();
            c.says_yes();
            closes(&mut c.w, "a new press");
            assert_eq!(c.service.count(ANSWER), 1, "{code}");
        } else {
            c.declines();
        }
    }
}

/// The answer to the signature is lost on the way: the person may have said
/// yes, but nothing is asked or sent again by itself.
#[test]
fn a_lost_signature_is_not_asked_for_again() {
    let mut c = Card::offered(Key::Vault, &card(ID));
    c.allow();
    c.vault_says(Say::Lost);
    c.both();
    c.rest();
    assert_eq!(status(&c.w).as_deref(), Some(Status::NotSent.words()));
    c.sent_nothing("lost");
    assert_eq!(c.asked(), 1);
}

/// A signature by another key, or over another text, is never sent.
#[test]
fn a_signature_that_does_not_fit_is_never_sent() {
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    let foreign = |bytes: &[u8], memory: &MemoryStore| {
        let (signature, _) = store::test_vault_signature(memory, bytes);
        let signature = URL_SAFE_NO_PAD.encode(signature);
        Say::Body(json!({"result": {"signature_b64url": signature}}))
    };
    for other_key in [true, false] {
        let mut c = Card::offered(Key::Vault, &card(ID));
        c.allow();
        let say = if other_key {
            let input = c.service.params(SIGN)[0]["input_b64url"].clone();
            let input = URL_SAFE_NO_PAD.decode(input.as_str().unwrap()).unwrap();
            foreign(&input, &MemoryStore::default())
        } else {
            foreign(b"another text", &c.service.vault())
        };
        c.vault_says(say);
        c.both();
        c.rest();
        assert_eq!(status(&c.w).as_deref(), Some(Status::NotSent.words()));
        c.sent_nothing("a signature that doesn’t fit");
    }
}

/// The vault has no key any more: what is registered is read again, and the
/// review offers the set-up the state calls for, with no Allow in between.
#[test]
fn a_key_the_vault_lost_leads_back_to_set_up() {
    let mut c = Card::offered(Key::Vault, &card(ID));
    c.allow();
    c.service.vault_keeps_key(false);
    c.vault_says(Say::Body(refused("permanent", "approver_key_missing")));
    c.w.until("the question answered", |s| {
        let drawn = drawn(s);
        assert!(
            drawn.as_ref().is_none_or(|drawn| drawn.allow.is_none()),
            "Allow with a key that is gone"
        );
        drawn.is_some_and(|drawn| matches!(drawn.setup, Some(Setup::Offer(_))))
    });
    assert_eq!(
        keys(c.w.state()).registration.local_state(),
        Some(LocalState::Off)
    );
    c.sent_nothing("no key");
    assert_eq!(c.asked(), 1);
}
