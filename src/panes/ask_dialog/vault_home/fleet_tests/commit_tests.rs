//! What follows a fleet card's Allow on this computer's list once its
//! commit is handed to the vault: what each reply of the vault and then of
//! Approvals lets the app send, in the window that pressed and in a fresh
//! opening of the same filing, which stands in for another window (one
//! card is open in one window at a time). The vault and Approvals are
//! recorders here, and each call is answered by the test.

use serde_json::{Value, json};
use subc_client_rs::CallError;

use alfonso_core::wire::Op;
use alfonso_core::wire::vault_answer::{NEVER_REACHED, NONE_ALLOWED, Stopped};

use super::*;

/// The request the served local v4 card's statement asks for.
pub(super) const V4_REQUEST: &str = "01HF7YAT000000000000000001";

/// The vault's reply granting `request`, as the vault worker recording
/// wraps it.
pub(super) fn granted(request: &str) -> Value {
    json!({"result": {"results": [{"request_id": request, "outcome": "granted"}]}})
}

/// The vault's reply that the person's check turned the commit down.
pub(super) fn turned_down(error: Value) -> Value {
    json!({"result": {"error": error}})
}

/// A v1.9 recording's request and reply, by file name.
pub(super) fn recording(name: &str) -> Value {
    let path = format!(
        "{}/fixtures/secret-use-fleet-statements-v1.9/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap()
}

/// What the card says once the vault holds the grant and no answer from
/// the press is known to have reached the card, with `why` after it.
pub(super) fn holds(why: &str) -> String {
    Stopped::Unanswered(why.to_owned()).message()
}

/// The one button's words after a lost reply of the vault, and after its yes.
pub(super) const AGAIN: Option<&str> = Some("Try again");
pub(super) const ANSWER_AGAIN: Option<&str> = Some("Send the answer again");

impl Fleet {
    pub(super) fn calls(&self, op: Op) -> Vec<Value> {
        self.called
            .borrow()
            .iter()
            .filter(|call| call.op == op)
            .map(|call| call.body.clone())
            .collect()
    }

    pub(super) fn commits(&self) -> usize {
        self.calls(Op::VaultSecretApprove).len()
    }

    /// The one choice a grant took, as sent to Approvals: never a Decline.
    pub(super) fn choices(&self) -> Vec<Value> {
        self.calls(Op::ConsentAnswer)
            .into_iter()
            .filter(|call| call["params"]["choiceId"] != "decline")
            .collect()
    }

    /// Answers the newest call still on its way with `reply`.
    pub(super) fn answer(&mut self, reply: Result<Value, CallError>) {
        let sender = self
            .called
            .borrow_mut()
            .iter_mut()
            .rev()
            .find_map(|call| call.reply.take())
            .expect("a call on its way");
        let _ = sender.send(reply.map(|body| serde_json::to_vec(&body).unwrap()));
        self.update(|_| {});
    }

    /// Loses the reply to the newest call still on its way.
    pub(super) fn lose(&mut self) {
        drop(
            self.called
                .borrow_mut()
                .iter_mut()
                .rev()
                .find_map(|call| call.reply.take()),
        );
        self.update(|_| {});
    }

    /// What the card's failure line says now.
    pub(super) fn says(&self) -> Option<String> {
        match &*self.rt.state.windows.first().dialog {
            Some(Dialog::Ask(opened)) => opened.exchange.failure.clone(),
            _ => None,
        }
    }

    /// Whether the window shows `words`.
    pub(super) fn reads(&self, words: &str) -> bool {
        self.rt
            .elements()
            .into_iter()
            .any(|node| !node.exiting && node.text.as_deref() == Some(words))
    }

    /// What the card says once it is over.
    pub(super) fn over(&self) -> Option<String> {
        match &*self.rt.state.windows.first().dialog {
            Some(Dialog::Ask(opened)) => opened.exchange.over.clone(),
            _ => None,
        }
    }

    /// The card's list drops it, as the list's watch tells.
    pub(super) fn leaves_its_list(&mut self) {
        let id = self.id.clone();
        self.update(move |s| {
            s.data.approvals.apply(Update::All(vec![]));
            s.model.asks.retain(|ask| ask.id != id);
        });
    }

    pub(super) fn decline_drawn(&self) -> bool {
        self.drawn("option-2")
    }

    /// Presses Allow and, twice, Decline, by their keys, and checks that
    /// nothing at all was sent for any of them.
    pub(super) fn sends_nothing_more(&mut self, why: &str) {
        let (commits, choices, sent) = (self.commits(), self.choices().len(), self.sent().len());
        self.press("1");
        self.press("2");
        self.press("2");
        assert_eq!(self.commits(), commits, "{why}: no commit");
        assert_eq!(self.choices().len(), choices, "{why}: no choice");
        assert_eq!(self.sent().len(), sent, "{why}: no Decline");
    }

    pub(super) fn set_clock(&mut self, at: i64) {
        self.update(move |s| s.test_clock.as_ref().unwrap().set(at));
    }
}

/// On the served local v4 card, for each duration it offers, and on the
/// local-v2 card, once: one press hands exactly one commit to the vault,
/// with the card's id as its reference and an envelope naming the
/// statement's request, the duration, F as the approving device and the
/// grant's end worked out from the app's clock. A grant, bare or inside
/// `result`, then takes the one choice, which is exactly the recorded
/// choice-only Allow. Approvals tells its list's watch of the answer before
/// it replies, so the card is gone from the list by then: the window says
/// nothing of that, and the reply closes it. Nothing is ever sent again.
#[test]
fn a_grant_takes_the_one_recorded_choice_and_nothing_follows_it() {
    let _on = fleet_secret_card::allow_for_tests();
    for (name, keys, duration, span, allow, bare) in [
        (
            V4,
            &[][..],
            "once",
            600_000,
            "local-desktop-v4-allow.json",
            false,
        ),
        (
            V4,
            &["t"][..],
            "session",
            86_400_000,
            "local-desktop-v4-allow.json",
            true,
        ),
        (
            LOCAL_V2,
            &[][..],
            "once",
            600_000,
            "local-desktop-local-v2-allow.json",
            false,
        ),
    ] {
        let record = served(name);
        let card = card_of(&record);
        let at = card.created_at + 60_000;
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        for key in keys {
            w.press(key);
        }
        w.press("1");
        let commits = w.calls(Op::VaultSecretApprove);
        assert_eq!(commits.len(), 1, "{name} {duration}");
        let params = &commits[0]["params"];
        assert_eq!(params["card_ref"], "el_1");
        let envelope = alfonso_core::wire::vault_approval::test_envelope(
            params["envelope_b64url"].as_str().unwrap(),
        );
        let request = &record["secretUse"]["items"][0]["request_id"];
        assert_eq!(envelope["items"][0]["request_id"], *request);
        assert_eq!(envelope["duration"], duration);
        assert_eq!(envelope["device_fingerprint"], F);
        assert_eq!(envelope["issued_at_ms"], at);
        assert_eq!(envelope["grant_expires_at_ms"], at + span);
        assert!(w.choices().is_empty(), "no choice before the grant");
        let grant = granted(request.as_str().unwrap());
        w.answer(Ok(if bare { grant["result"].clone() } else { grant }));
        let choices = w.choices();
        assert_eq!(choices.len(), 1, "{name} {duration}: the one choice");
        assert_eq!(choices[0]["params"], recording(allow)["params"], "{allow}");
        w.leaves_its_list();
        assert_eq!((w.says(), w.over()), (None, None), "{name}: its own answer");
        w.answer(Ok(recording(allow)["reply"].clone()));
        assert!(
            w.rt.state.windows.first().dialog.is_none(),
            "{name}: closed by the reply"
        );
        assert_eq!((w.commits(), w.choices().len()), (1, 1), "{name}");
        assert!(w.sent().is_empty());
    }
}

/// When the choice's reply is lost, the card offers only to send the answer
/// again. Once its list drops it, it says that the person allowed it: the
/// vault had granted before the choice went, so nobody else did.
#[test]
fn a_card_that_leaves_after_a_lost_reply_says_who_allowed_it() {
    let _on = fleet_secret_card::allow_for_tests();
    let mut w = Fleet::open(&card_of(&served(V4)), Some(fleet_home(F)), trusted);
    w.press("1");
    w.answer(Ok(granted(V4_REQUEST)));
    assert_eq!(w.choices().len(), 1);
    w.lose();
    assert_eq!((w.says(), w.over()), (None, None));
    assert!(!w.allow_drawn() && !w.decline_drawn());
    assert_eq!(w.goes_on_with().as_deref(), ANSWER_AGAIN);
    w.sends_nothing_more("a lost reply");
    w.leaves_its_list();
    assert_eq!(w.over().as_deref(), Some("You allowed this."));
    assert_eq!((w.commits(), w.choices().len()), (1, 1));
}

/// The one choice goes by itself only while the press's window still shows
/// the very review the grant was made from, on the clock at that moment: when
/// the card changed, the dialog closed, the deadline passed or the connection
/// was replaced meanwhile, no choice goes, and the card says the vault holds
/// the approval. On the filing that was granted, unchanged, a press then sends
/// that same choice. No Decline is offered, which would say "no access"
/// beside the grant, and never a second commit.
#[test]
fn no_choice_goes_unless_the_granted_review_is_still_shown() {
    let _on = fleet_secret_card::allow_for_tests();
    let record = served(V4);
    let card = card_of(&record);
    let expires = card.expires_at.unwrap();
    let mut restated = record.clone();
    restated["noAnswer"] = json!("If nobody answers, the key stays unused.");
    let restated = card_of(&restated);
    let relisted = card.clone();
    type Change = Box<dyn FnOnce(&mut App)>;
    let changes: [(&str, Change, bool); 4] = [
        (
            "the card changed",
            Box::new(move |s| {
                listed_here(s, Update::All(vec![restated]));
            }),
            false,
        ),
        (
            "the dialog closed",
            Box::new(|s| *s.windows.first_mut().dialog = None),
            true,
        ),
        (
            "the deadline passed",
            Box::new(move |s| s.test_clock.as_ref().unwrap().set(expires)),
            false,
        ),
        (
            "a new connection",
            // The card's watch lists it again over the new connection.
            Box::new(move |s| {
                connected(s, EPOCH + 1, Some(M));
                listed_here(s, Update::All(vec![relisted]));
            }),
            true,
        ),
    ];
    for (why, change, unchanged) in changes {
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        w.press("1");
        w.update(change);
        w.answer(Ok(granted(V4_REQUEST)));
        assert!(w.choices().is_empty(), "{why}: no choice");
        if w.rt.state.windows.first().dialog.is_some() {
            assert_eq!(w.says().as_deref(), Some(&*holds("")), "{why}");
        }
        if unchanged {
            w.update(|s| *s.windows.first_mut().dialog = None);
            w.reopen();
            assert!(!w.allow_drawn(), "{why}: never a second commit");
            assert!(!w.decline_drawn(), "{why}: the grant stands");
            assert_eq!(w.goes_on_with().as_deref(), ANSWER_AGAIN, "{why}");
            w.sends_nothing_more(why);
            w.go_on();
            assert_eq!(
                w.choices()[0]["params"],
                recording("local-desktop-v4-allow.json")["params"]
            );
            assert_eq!(w.goes_on_with(), None, "{why}: on its way");
            w.answer(Ok(recording("local-desktop-v4-allow.json")["reply"].clone()));
            assert!(w.rt.state.windows.first().dialog.is_none(), "{why}");
        } else {
            assert!(!w.allow_drawn(), "{why}");
            w.press("1");
            assert!(w.choices().is_empty(), "{why}");
        }
        assert_eq!(w.commits(), 1, "{why}");
    }
}

/// The vault refusing the one request, in a well-formed row, ends this
/// Allow: no choice, never a new commit, and one fresh Decline of the
/// card, in this opening or a fresh one, and nothing after it.
#[test]
fn a_refused_request_ends_this_allow_and_leaves_one_decline() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.answer(Ok(
        json!({"result": {"results": [{"request_id": V4_REQUEST, "outcome": "refused", "code": "superseded"}]}}),
    ));
    assert!(w.choices().is_empty());
    assert_eq!(w.says().as_deref(), Some(NONE_ALLOWED));
    assert!(!w.allow_drawn() && w.decline_drawn());
    w.reopen();
    assert!(!w.allow_drawn() && w.decline_drawn());
    w.declines();
    w.sends_nothing_more("after the Decline");
    assert_eq!(w.commits(), 1);
}

/// The person's check turning the commit down frees the filing only for a
/// new press. A wait it asks for counts from the reply's arrival on the
/// app's clock: received at T with 500 ms, a press at T + 499 spends its
/// own gate operation and commits nothing, even in a fresh opening, and a
/// press at T + 500 commits again. Decline works meanwhile. Without a
/// wait, a new press commits at once; a wait that can't be read proves
/// nothing, and nothing more goes.
#[test]
fn a_check_turned_down_frees_the_filing_for_a_new_press_after_its_wait() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let at = card.created_at + 60_000;
    let backoff = turned_down(
        json!({"code": "approval_declined", "reason": "backoff", "retry_after_ms": 500}),
    );

    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.answer(Ok(backoff.clone()));
    assert_eq!(
        w.says().as_deref(),
        Some("This computer stopped asking. Try again in 1 s.")
    );
    assert!(w.choices().is_empty());
    w.reopen();
    w.set_clock(at + 499);
    assert!(w.allow_drawn(), "shown, refused until the wait is over");
    crate::gate::take_authorized();
    w.press("1");
    assert_eq!(
        crate::gate::take_authorized(),
        [answering("el_1", fleet_secret_card::ALLOW)],
        "the early press spent its own operation"
    );
    assert_eq!(w.commits(), 1, "barred strictly before the wait's end");
    w.set_clock(at + 500);
    w.press("1");
    assert_eq!(w.commits(), 2, "a new press once the wait is over");

    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.answer(Ok(backoff));
    w.reopen();
    assert!(w.decline_drawn());
    w.declines();
    assert!(!w.allow_drawn());
    w.sends_nothing_more("after the Decline");

    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.answer(Ok(turned_down(
        json!({"class": "permanent", "code": "approval_declined", "reason": "person"}),
    )));
    assert_eq!(
        w.says().as_deref(),
        Some("You didn\u{2019}t confirm. Nothing was allowed.")
    );
    w.reopen();
    w.press("1");
    assert_eq!(w.commits(), 2, "no wait asked for");

    for delay in [json!("500"), json!(-1)] {
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        w.press("1");
        w.answer(Ok(turned_down(
            json!({"code": "approval_declined", "reason": "backoff", "retry_after_ms": delay}),
        )));
        assert_eq!(w.says(), Some(Stopped::Unconfirmed.message()), "{delay}");
        w.reopen();
        assert!(!w.allow_drawn() && !w.decline_drawn(), "{delay}");
        w.sends_nothing_more("a wait that can't be read");
    }
}

/// After every other outcome of the commit the vault may hold a grant:
/// another refusal the vault words, recognized or not, a reply that mixes a
/// result with an error at the top or inside it, rows too many or for another
/// request, and a lost reply. No choice goes, the card says the vault may
/// hold the approval, and in any opening it offers only to try again, which
/// sends the very same commit: the vault answers that as it did before. A
/// Decline would say "no access" beside a grant that may exist.
#[test]
fn after_a_doubtful_reply_only_the_same_commit_goes_again() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let row = json!({"request_id": V4_REQUEST, "outcome": "granted"});
    let replies: [(&str, Option<Value>); 8] = [
        (
            "secret_home_elsewhere",
            Some(turned_down(json!({
                "code": "secret_home_elsewhere",
                "remedy_member": "fed-computer:55555555555555555555555555555555"
            }))),
        ),
        (
            "approval_unavailable",
            Some(turned_down(
                json!({"code": "approval_unavailable", "reason": "timeout"}),
            )),
        ),
        (
            "an unknown reason",
            Some(turned_down(json!({"code": "mode_unsupported"}))),
        ),
        (
            "an error beside the result",
            Some(
                json!({"result": {"results": [row]}, "error": {"code": "approval_declined", "reason": "person"}}),
            ),
        ),
        (
            "an error inside the result",
            Some(
                json!({"result": {"results": [row], "error": {"code": "approval_declined", "reason": "person"}}}),
            ),
        ),
        (
            "a row too many",
            Some(
                json!({"result": {"results": [row, {"request_id": "01HF7YAT000000000000000002", "outcome": "granted"}]}}),
            ),
        ),
        (
            "another request",
            Some(granted("01HF7YAT000000000000000002")),
        ),
        ("a lost reply", None),
    ];
    for (why, reply) in replies {
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        w.press("1");
        match reply {
            Some(reply) => w.answer(Ok(reply)),
            None => w.lose(),
        }
        assert!(w.choices().is_empty(), "{why}");
        assert_eq!(w.says(), Some(Stopped::Unconfirmed.message()), "{why}");
        assert!(!w.allow_drawn() && !w.decline_drawn(), "{why}");
        w.reopen();
        assert!(!w.allow_drawn() && !w.decline_drawn(), "{why}");
        w.sends_nothing_more(why);
        assert_eq!(w.commits(), 1, "{why}");
        assert_eq!(w.goes_on_with().as_deref(), AGAIN, "{why}");
        w.go_on();
        let commits = w.calls(Op::VaultSecretApprove);
        assert_eq!(commits.len(), 2, "{why}");
        assert_eq!(commits[0], commits[1], "{why}: the same request");
        assert_eq!(w.goes_on_with(), None, "{why}: one question at a time");
        w.answer(Ok(granted(V4_REQUEST)));
        assert_eq!(w.goes_on_with().as_deref(), ANSWER_AGAIN, "{why}");
        w.go_on();
        assert_eq!((w.commits(), w.choices().len()), (2, 1), "{why}");
    }
}

/// The vault takes a commit for two minutes. Sent again later, one it never
/// granted comes back refused as invalid, which proves that nothing stands:
/// the card says so and is as before the first press.
#[test]
fn a_commit_the_vault_never_granted_leaves_a_fresh_card() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.lose();
    w.go_on();
    w.answer(Ok(json!({"result": {"results": [
        {"request_id": V4_REQUEST, "outcome": "refused", "code": "approval_invalid"}
    ]}})));
    assert_eq!(
        w.says().as_deref(),
        Some("Nothing was allowed. Allow it again.")
    );
    assert!(w.allow_drawn() && w.decline_drawn() && w.goes_on_with().is_none());
    w.set_clock(card.created_at + 90_000);
    w.press("1");
    let commits = w.calls(Op::VaultSecretApprove);
    assert_eq!(commits.len(), 3);
    assert_ne!(commits[1], commits[2], "a new envelope");
}

/// The client can send a commit again after an attempt that may have
/// arrived, so an error that speaks of its last attempt alone proves
/// nothing: the filing stays held, and no second Allow is offered.
#[test]
fn a_commit_with_no_proof_that_it_never_left_offers_no_second_allow() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.answer(Err(CallError::NotSent(
        "the last attempt never left".into(),
    )));
    assert!(w.choices().is_empty());
    assert_eq!(w.says(), Some(Stopped::Unconfirmed.message()));
    w.reopen();
    assert!(!w.allow_drawn() && !w.decline_drawn());
    w.sends_nothing_more("after an unproven commit");
    assert_eq!(w.commits(), 1);
}

/// What the transport proves never left frees only what it may, for a new
/// press only. A commit never sent, or never handed to a connection at
/// all, lets a fresh press commit again, or decline. A choice never sent
/// after a grant leaves only that choice: never a second commit, and no
/// Decline beside the grant. A Decline that went, whatever came back, leaves
/// nothing further.
#[test]
fn unsent_steps_free_only_what_they_may_for_a_new_press() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let not_sent = || Err(alfonso_core::wire::no_link());

    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.answer(not_sent());
    assert_eq!(w.says().as_deref(), Some(NEVER_REACHED));
    w.reopen();
    assert!(w.allow_drawn() && w.decline_drawn());
    w.press("1");
    assert_eq!(w.commits(), 2, "a new press commits");
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.answer(not_sent());
    w.reopen();
    w.declines();
    w.sends_nothing_more("after the Decline");

    // No connection to hand the commit to: the same, said the same way.
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.update(|s| s.panes.ask_dialog.vault_wire = None);
    w.press("1");
    assert_eq!(w.says().as_deref(), Some(NEVER_REACHED));
    assert_eq!(w.handoffs(), 0);

    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.answer(Ok(granted(V4_REQUEST)));
    assert_eq!(w.choices().len(), 1);
    w.answer(not_sent());
    assert!(
        w.says().is_some_and(|said| said.starts_with(&holds(""))),
        "{:?}",
        w.says()
    );
    w.reopen();
    assert!(!w.allow_drawn(), "never a second commit");
    crate::gate::take_authorized();
    w.press("1");
    assert_eq!(w.commits(), 1);
    assert!(!w.decline_drawn(), "the grant stands");
    w.sends_nothing_more("after an unsent answer");
    assert_eq!(w.goes_on_with().as_deref(), ANSWER_AGAIN);
    w.go_on();
    let choices = w.choices();
    assert_eq!((w.commits(), choices.len()), (1, 2));
    assert_eq!(choices[0], choices[1]);

    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.declines();
    w.answer(not_sent());
    assert_eq!(
        w.says(),
        Some(alfonso_core::wire::out_of_reach(
            "cingulate",
            &alfonso_core::wire::no_link()
        )),
        "what kept the Decline from leaving, and no word of trying again"
    );
    w.reopen();
    assert!(!w.allow_drawn() && !w.decline_drawn());
    w.sends_nothing_more("after an unsent Decline");
    assert_eq!((w.commits(), w.sent().len()), (0, 1));
}

/// One filing's commit goes once for the whole app: a fresh opening, or
/// the card shown again over a replacement connection, sends no second
/// commit before the first reply, after a lost reply or after a grant.
#[test]
fn a_fresh_opening_or_connection_never_commits_the_filing_again() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    for after in ["on its way", "lost", "granted"] {
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        w.press("1");
        match after {
            "lost" => w.lose(),
            "granted" => w.answer(Ok(granted(V4_REQUEST))),
            _ => {}
        }
        w.reopen();
        assert!(!w.allow_drawn(), "{after}");
        crate::gate::take_authorized();
        w.press("1");
        w.update(|s| *s.windows.first_mut().dialog = None);
        w.update(|s| connected(s, EPOCH + 1, Some(M)));
        w.reopen();
        assert!(!w.allow_drawn(), "{after}: a replacement connection");
        w.press("1");
        assert_eq!(w.commits(), 1, "{after}");
    }
}

/// While this computer's M isn't known, a Decline still holds its filing
/// against any Allow of the same card and round: one that went first
/// bars every later Allow, when M arrives and across a reconnect, and an
/// Allow on its way bars the Decline of a fresh opening that has lost M.
#[test]
fn a_decline_without_m_holds_against_any_allow_of_its_filing() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, Some(fleet_home(F)), |s| connected(s, EPOCH, None));
    w.allow_quiet("M has not answered yet");
    assert!(w.decline_drawn());
    w.declines();
    assert!(!w.allow_drawn(), "the Decline holds without M");
    w.update(|s| {
        s.data
            .approval_keys
            .shared_description(Some((EPOCH, M.to_owned())));
    });
    w.reopen();
    assert!(!w.allow_drawn(), "M arrived");
    w.press("1");
    w.update(|s| *s.windows.first_mut().dialog = None);
    w.update(|s| connected(s, EPOCH + 1, Some(M)));
    w.reopen();
    assert!(!w.allow_drawn(), "a reconnect");
    w.sends_nothing_more("after the Decline");
    assert_eq!(w.commits(), 0);

    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.press("1");
    w.update(|s| *s.windows.first_mut().dialog = None);
    w.update(|s| connected(s, EPOCH + 1, None));
    w.reopen();
    assert!(!w.decline_drawn(), "an Allow on its way");
    w.sends_nothing_more("M lost");
    assert_eq!(w.commits(), 1);
}

/// A card asking for the person's check (a synthetic control: the vault
/// files none) takes one check from the vault for the commit and leaves the
/// second to Approvals, inside the one choice: the app asks nothing more of
/// the person. Approvals then refusing for want of that check doesn't undo
/// the grant, which the card still says, and only that answer goes again.
#[test]
fn a_card_asking_for_presence_leaves_the_second_check_to_approvals() {
    let _on = fleet_secret_card::allow_for_tests();
    let mut record = served(V4);
    record["requirePresence"] = json!(true);
    let card = card_of(&record);
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    crate::gate::take_authorized();
    w.press("1");
    assert_eq!(
        crate::gate::take_authorized(),
        [answering("el_1", fleet_secret_card::ALLOW)],
        "one press, one operation"
    );
    w.answer(Ok(granted(V4_REQUEST)));
    let choices = w.choices();
    assert_eq!(choices.len(), 1);
    assert_eq!(
        choices[0]["params"],
        recording("local-desktop-v4-allow.json")["params"]
    );
    assert!(crate::gate::take_authorized().is_empty(), "no other prompt");
    w.answer(Ok(
        json!({"error": {"code": "elicitation_presence_required"}}),
    ));
    assert_eq!(
        w.says(),
        Some(holds(alfonso_core::wire::consent::PRESENCE_REQUIRED))
    );
    assert!(!w.allow_drawn() && !w.decline_drawn());
    w.reopen();
    w.sends_nothing_more("after the refused choice");
    assert_eq!(w.goes_on_with().as_deref(), ANSWER_AGAIN);
    assert_eq!((w.commits(), w.choices().len()), (1, 1));
}
