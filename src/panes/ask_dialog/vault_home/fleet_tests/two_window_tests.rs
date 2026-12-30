//! A fleet card's Allow on this computer's list across two windows. One
//! window at most shows the card: window A presses, then the card leaves
//! A, moved as it stands or opened afresh in window B, and each reply of
//! the vault or Approvals lands while B polls. What A's press started is
//! A's alone: B never sends its choice, and B's own presses may do only
//! what each outcome leaves possible. While A still shows the review the
//! grant was made from, the grant's one choice goes even when B polls.

use alfonso_core::one_holder::Activation;
use rune::{Key, KeyEvent, Mods};
use subc_client_rs::CallError;

use alfonso_core::wire::vault_answer::{NEVER_REACHED, Stopped};

use super::commit_tests::{V4_REQUEST, granted, holds, recording, turned_down};
use super::lost_status_tests::record_status;
use super::*;
use crate::dialog::one_holder::{answer_raises, take_raised};
use crate::panes::ask_dialog::approval_view::VAULT_RETRY;
use crate::screen_tests::window_draws::{in_window, two_windows};
use crate::state::WindowId;

#[test]
fn lost_vault_status_follows_the_card_between_windows_without_a_second_read() {
    let _on = fleet_secret_card::allow_for_tests();
    let mut two = Two::open();
    record_status(&mut two.w);
    two.w.press("1");
    two.w.lose();
    assert_eq!(two.w.goes_on_with().as_deref(), Some("Try again"));
    two.move_to_b();
    two.w.leaves_its_list();
    two.settle_b_first();
    assert_eq!(two.w.calls(alfonso_core::wire::Op::ConsentGet).len(), 1);
    two.reply_while_b_polls(Err(CallError::OutcomeUnknown("lost read".into())));
    let shown = two.w.rt.with_window(&two.b, |rt| {
        crate::screen_tests::top_of(rt, alfonso_core::vault_view::LOOK_IN_PERMISSIONS).is_some()
    });
    assert_eq!(shown, Some(true));
    assert!(!two.b_drawn(VAULT_RETRY));
    assert_eq!(two.shown(None), None);
    assert_eq!(two.w.commits(), 1);
    assert!(two.w.choices().is_empty());
    assert_eq!(two.w.calls(alfonso_core::wire::Op::ConsentGet).len(), 1);
}

/// The served local v4 card open in window A of two, trusted for Allow,
/// and window B's key.
struct Two {
    w: Fleet,
    b: String,
}

impl Two {
    fn open() -> Self {
        let card = card_of(&served(V4));
        let (rt, b) = two_windows();
        let w = Fleet::open_in(rt, &card, Some(fleet_home(F)), trusted);
        let two = Self { w, b };
        assert_eq!(two.shown(None).as_deref(), Some("el_1"));
        two
    }

    fn b(&self) -> Option<&str> {
        Some(self.b.as_str())
    }

    fn b_id(&self) -> WindowId {
        self.w.rt.state.windows.id(self.b()).expect("B is open")
    }

    /// The card the window `window` shows, by id.
    fn shown(&self, window: Option<&str>) -> Option<String> {
        match &*self.w.rt.state.windows.get(window).dialog {
            Some(Dialog::Ask(opened)) => Some(opened.id.clone()),
            _ => None,
        }
    }

    /// What B's card says on its failure line.
    fn b_says(&self) -> Option<String> {
        match &*self.w.rt.state.windows.get(self.b()).dialog {
            Some(Dialog::Ask(opened)) => opened.exchange.failure.clone(),
            _ => None,
        }
    }

    /// Lets B draw until it settles, then A.
    fn settle_b_first(&mut self) {
        self.w
            .rt
            .with_window(&self.b, |window| settle(window, 3))
            .expect("B is open");
        settle(&mut self.w.rt, 3);
    }

    fn b_drawn(&mut self, key: &str) -> bool {
        self.w
            .rt
            .with_window(&self.b, |window| {
                settle(window, 3);
                window
                    .elements()
                    .into_iter()
                    .any(|node| !node.exiting && node.key.as_deref() == Some(key))
            })
            .expect("B is open")
    }

    /// Presses the number key `digit` once in B.
    fn press_b(&mut self, digit: &str) {
        self.w
            .rt
            .with_window(&self.b, |window| {
                window.key(KeyEvent {
                    key: Key::Text(digit.into()),
                    mods: Mods::default(),
                });
                settle(window, 3);
            })
            .expect("B is open");
        settle(&mut self.w.rt, 3);
    }

    /// Closes the card in A and opens it afresh in B.
    fn open_afresh_in_b(&mut self) {
        self.w.update(|s| *s.windows.first_mut().dialog = None);
        let id = self.w.id.clone();
        in_window(&mut self.w.rt, &self.b, move |s, tx| {
            let here = s.windows.id_of(tx.window_key());
            assert!(crate::panes::ask_dialog::open(s, By::Itself(here), &id));
        });
        self.settle_b_first();
        assert_eq!(self.shown(None), None, "one holder");
        assert_eq!(self.shown(self.b()).as_deref(), Some("el_1"));
    }

    /// Moves the card, as it stands, from A to B, as a press in B does
    /// where the system won't bring A forward.
    fn move_to_b(&mut self) {
        answer_raises(Activation::Unsupported);
        take_raised();
        let id = self.w.id.clone();
        in_window(&mut self.w.rt, &self.b, move |s, tx| {
            assert!(crate::panes::ask_dialog::open(s, By::Press(tx), &id));
            *s.windows.get_mut(tx.window_key()).gate = Gate::settled(crate::gate::now(s));
        });
        self.settle_b_first();
        assert_eq!(self.shown(None), None, "the card left A");
        assert_eq!(self.shown(self.b()).as_deref(), Some("el_1"));
    }

    /// Answers the newest call still on its way with `reply`, then lets B
    /// alone draw, so B's poll is the one that takes it.
    fn reply_while_b_polls(&mut self, reply: Result<serde_json::Value, CallError>) {
        let sender = self
            .w
            .called
            .borrow_mut()
            .iter_mut()
            .rev()
            .find_map(|call| call.reply.take())
            .expect("a call on its way");
        let _ = sender.send(reply.map(|body| serde_json::to_vec(&body).unwrap()));
        self.w
            .rt
            .with_window(&self.b, |window| settle(window, 3))
            .expect("B is open");
    }

    /// Loses the reply to the newest call still on its way while B alone
    /// draws.
    fn lose_while_b_polls(&mut self) {
        drop(
            self.w
                .called
                .borrow_mut()
                .iter_mut()
                .rev()
                .find_map(|call| call.reply.take()),
        );
        self.w
            .rt
            .with_window(&self.b, |window| settle(window, 3))
            .expect("B is open");
    }

    /// Presses Allow and, twice, Decline in B, and checks that nothing at
    /// all was sent for any of them.
    fn b_sends_nothing_more(&mut self, why: &str) {
        let (commits, choices, sent) = (
            self.w.commits(),
            self.w.choices().len(),
            self.w.sent().len(),
        );
        self.press_b("1");
        self.press_b("2");
        self.press_b("2");
        assert_eq!(self.w.commits(), commits, "{why}: no commit");
        assert_eq!(self.w.choices().len(), choices, "{why}: no choice");
        assert_eq!(self.w.sent().len(), sent, "{why}: no Decline");
    }

    /// Declines in B, readied and then pressed, and checks that exactly
    /// one Decline went.
    fn b_declines(&mut self) {
        let before = self.w.sent().len();
        self.press_b("2");
        self.press_b("2");
        let sent = self.w.sent();
        assert_eq!(sent.len(), before + 1, "one Decline from B");
        assert_eq!(sent[before]["params"]["choiceId"], "decline");
    }

    /// The window whose press holds the filing's commit or grant now.
    fn owner(&self) -> Option<WindowId> {
        self.w
            .rt
            .state
            .panes
            .ask_dialog
            .fleet_attempts
            .handed_on()
            .next()
            .and_then(|(owner, _)| owner.copied())
    }
}

/// The positive control: A presses, and the grant lands while B polls.
/// A still shows the unchanged review the grant was made from, so the
/// grant's one choice goes, exactly as recorded, once.
#[test]
fn a_grant_landing_while_b_polls_sends_the_one_choice_a_still_owns() {
    let _on = fleet_secret_card::allow_for_tests();
    let mut t = Two::open();
    let a = t.w.rt.state.windows.first_id();
    t.w.press("1");
    assert_eq!(t.w.commits(), 1);
    assert_eq!(t.owner(), Some(a));
    t.reply_while_b_polls(Ok(granted(V4_REQUEST)));
    let choices = t.w.choices();
    assert_eq!(choices.len(), 1, "taken while B polled");
    assert_eq!(
        choices[0]["params"],
        recording("local-desktop-v4-allow.json")["params"]
    );
    assert_eq!(t.shown(t.b()), None, "B shows nothing of it");
    t.settle_b_first();
    t.w.sends_nothing_more("in A after the choice");
    assert_eq!((t.w.commits(), t.w.choices().len()), (1, 1));
}

/// A presses, then the card leaves A, moved as it stands or opened afresh
/// in B, before the grant lands while B polls. A no longer shows the
/// review the grant was made from, so no choice goes by itself, from B or
/// anywhere: B says the vault holds the approval and offers neither Allow nor
/// Decline, only to send the answer again.
#[test]
fn a_delayed_grant_sends_no_choice_from_another_window_or_a_fresh_opening() {
    let _on = fleet_secret_card::allow_for_tests();
    for moved in [true, false] {
        let why = if moved {
            "moved to B"
        } else {
            "opened afresh in B"
        };
        let mut t = Two::open();
        t.w.press("1");
        if moved {
            t.move_to_b();
        } else {
            t.open_afresh_in_b();
        }
        t.reply_while_b_polls(Ok(granted(V4_REQUEST)));
        assert!(t.w.choices().is_empty(), "{why}: no choice");
        assert_eq!(t.b_says(), Some(holds("")), "{why}");
        t.settle_b_first();
        assert!(t.w.choices().is_empty(), "{why}: nor once A draws");
        assert!(!t.b_drawn("option-1"), "{why}: never a second commit");
        assert!(!t.b_drawn("option-2"), "{why}: the grant stands");
        assert!(t.b_drawn(VAULT_RETRY), "{why}");
        t.b_sends_nothing_more(why);
        assert_eq!((t.w.commits(), t.w.choices().len()), (1, 0), "{why}");
    }
}

/// A's commit reply lost while B shows the card starts nothing: B says
/// the vault may hold the approval, draws neither action, and no press in
/// B sends anything, Decline included.
#[test]
fn a_lost_commit_starts_nothing_from_another_window() {
    let _on = fleet_secret_card::allow_for_tests();
    let mut t = Two::open();
    t.w.press("1");
    t.open_afresh_in_b();
    t.lose_while_b_polls();
    assert_eq!(t.b_says(), Some(Stopped::Unconfirmed.message()));
    assert!(!t.b_drawn("option-1") && !t.b_drawn("option-2"));
    assert!(
        t.b_drawn(VAULT_RETRY),
        "the same commit may go from any window"
    );
    t.b_sends_nothing_more("after a lost commit");
    assert_eq!((t.w.commits(), t.w.choices().len()), (1, 0));
    assert!(t.w.sent().is_empty());
}

/// A's commit proven never sent, landing while B shows the card, frees
/// the filing only for a new press: B's own Allow press commits once, as
/// B's, or B's Decline goes once instead, and nothing follows it.
#[test]
fn an_unsent_commit_frees_only_a_new_press_in_another_window() {
    let _on = fleet_secret_card::allow_for_tests();
    let not_sent = || Err(alfonso_core::wire::no_link());
    let mut t = Two::open();
    t.w.press("1");
    t.move_to_b();
    t.reply_while_b_polls(not_sent());
    assert_eq!(t.b_says().as_deref(), Some(NEVER_REACHED));
    assert_eq!(t.w.commits(), 1, "nothing sent again by itself");
    assert!(t.b_drawn("option-1"));
    t.press_b("1");
    assert_eq!(t.w.commits(), 2, "B's own new press");
    assert_eq!(t.owner(), Some(t.b_id()));
    t.b_sends_nothing_more("B's commit on its way");

    let mut t = Two::open();
    t.w.press("1");
    t.open_afresh_in_b();
    t.reply_while_b_polls(not_sent());
    t.b_declines();
    t.b_sends_nothing_more("after B's Decline");
    assert_eq!(t.w.commits(), 1);
}

/// After a grant, A's choice proven never sent, landing while B shows the
/// card, leaves the grant with no answer: B offers no Allow and a press on it
/// commits nothing, and no Decline, which would deny the access the vault
/// gave. It offers only to send the answer again.
#[test]
fn an_unsent_choice_leaves_only_the_answer_to_send_in_another_window() {
    let _on = fleet_secret_card::allow_for_tests();
    let mut t = Two::open();
    t.w.press("1");
    t.w.answer(Ok(granted(V4_REQUEST)));
    assert_eq!(t.w.choices().len(), 1);
    t.open_afresh_in_b();
    t.reply_while_b_polls(Err(alfonso_core::wire::no_link()));
    assert!(
        t.b_says().is_some_and(|said| said.starts_with(&holds(""))),
        "{:?}",
        t.b_says()
    );
    assert!(!t.b_drawn("option-1"));
    t.press_b("1");
    assert_eq!(t.w.commits(), 1, "never a second commit");
    assert!(!t.b_drawn("option-2") && t.b_drawn(VAULT_RETRY));
    t.b_sends_nothing_more("the grant stands");
    assert_eq!((t.w.commits(), t.w.choices().len()), (1, 1));
}

/// The person's check asking for a wait, landing while B shows the card at
/// T: B's Allow stays drawn, a press there at T + 499 spends its own gate
/// operation and commits nothing, and one at T + 500 commits, as B's. B's
/// Decline goes meanwhile.
#[test]
fn a_wait_asked_for_bars_allow_in_another_window_until_it_is_over() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    let at = card.created_at + 60_000;
    let backoff = turned_down(
        serde_json::json!({"code": "approval_declined", "reason": "backoff", "retry_after_ms": 500}),
    );
    let mut t = Two::open();
    t.w.press("1");
    t.open_afresh_in_b();
    t.reply_while_b_polls(Ok(backoff.clone()));
    assert_eq!(
        t.b_says().as_deref(),
        Some("This computer stopped asking. Try again in 1 s.")
    );
    t.w.update(move |s| s.test_clock.as_ref().unwrap().set(at + 499));
    assert!(
        t.b_drawn("option-1"),
        "shown, refused until the wait is over"
    );
    crate::gate::take_authorized();
    t.press_b("1");
    assert_eq!(
        crate::gate::take_authorized(),
        [answering("el_1", fleet_secret_card::ALLOW)],
        "B's early press spent its own operation"
    );
    assert_eq!(t.w.commits(), 1);
    t.w.update(move |s| s.test_clock.as_ref().unwrap().set(at + 500));
    t.press_b("1");
    assert_eq!(t.w.commits(), 2, "a new press once the wait is over");
    assert_eq!(t.owner(), Some(t.b_id()));

    let mut t = Two::open();
    t.w.press("1");
    t.open_afresh_in_b();
    t.reply_while_b_polls(Ok(backoff));
    t.b_declines();
    t.b_sends_nothing_more("after B's Decline");
    assert_eq!(t.w.commits(), 1);
    assert!(t.w.choices().is_empty());
}

/// B's Decline, even proven never sent, leaves nothing further for the
/// filing: opened again in A, the card draws neither action and no press
/// there sends anything.
#[test]
fn a_decline_from_another_window_leaves_nothing_further_whatever_came_back() {
    let _on = fleet_secret_card::allow_for_tests();
    let mut t = Two::open();
    t.open_afresh_in_b();
    t.b_declines();
    t.reply_while_b_polls(Err(alfonso_core::wire::no_link()));
    in_window(&mut t.w.rt, &t.b, |s, tx| {
        *s.windows.get_mut(tx.window_key()).dialog = None;
    });
    t.w.reopen();
    assert_eq!(t.shown(None).as_deref(), Some("el_1"));
    assert!(!t.w.allow_drawn() && !t.w.drawn("option-2"));
    t.w.sends_nothing_more("after B's unsent Decline");
    assert_eq!(t.w.commits(), 0);
}
