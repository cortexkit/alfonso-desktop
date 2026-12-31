//! What makes a fleet card on this computer's list something an answer may
//! act on, and what follows an answer whose reply proved nothing.
//!
//! A card stands only once this computer's approval watch delivered it,
//! once, over the connection the app has now. Losing the watch, a listing
//! that holds the card twice, or a delivery over an older connection leaves
//! the card shown with neither action until a complete new listing serves
//! it again; a press drawn before that acts on nothing. A Decline lost on
//! its way, or a commit or choice whose outcome nobody knows, is followed by
//! one read of the card's own list over the connection the answer went
//! over: it sends nothing and frees nothing, and only a list read whole that
//! declares `secret-use-envelope`, as this app's do while it answers fleet
//! cards, can show the filing gone.

use std::cell::RefCell;
use std::rc::Rc;

use alfonso_core::wire::Op;
use alfonso_core::wire::consent::WatchDelivery;
use subc_client_rs::CallError;

use super::commit_tests::{V4_REQUEST, granted, holds, recording};
use super::*;

/// The flat host card Approvals served under the same id and round as the
/// local v4 card, for another statement.
const FLAT: &str = "v4-flat-host-get.json";

type Reply = tokio::sync::oneshot::Sender<Result<Vec<u8>, CallError>>;

/// Each page asked for, by its parameters, with the way to answer it, none
/// once answered.
type Asked = Rc<RefCell<Vec<(Value, Option<Reply>)>>>;

/// What a list declared before this app asked for fleet cards to be listed,
/// written out: such a list hides them.
const HIDING: [&str; 21] = [
    "option-group",
    "secret-use-approval",
    "sandbox-escape-approval",
    "vault-access-approval",
    "sandbox-escape-always",
    "transient-preview",
    "transient-preview-once",
    "option-presence",
    "vault-recovery-passkey",
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-batch",
    "flow-install-grants",
    "flow-install-entry-statements",
    "flow-install-fleet-statements",
    "served-time",
    "secret-rule-port",
    "folder-choice",
    "grant-card-batch-64",
    "option-grant",
];

/// What the app's own list declares while it answers fleet cards, written
/// out.
const DECLARING: [&str; 27] = [
    "option-group",
    "secret-use-approval",
    "sandbox-escape-approval",
    "vault-access-approval",
    "sandbox-escape-always",
    "transient-preview",
    "transient-preview-once",
    "option-presence",
    "vault-recovery-passkey",
    "grant-card",
    "grant-card-groups",
    "grant-card-secrets",
    "grant-card-batch",
    "flow-install-grants",
    "flow-install-entry-statements",
    "flow-install-fleet-statements",
    "served-time",
    "secret-rule-port",
    "secret-use-envelope",
    "grant-card-alternatives",
    "secret-hour",
    "grant-hour",
    "secret-sign-in",
    "secret-program-input",
    "folder-choice",
    "grant-card-batch-64",
    "option-grant",
];

fn page(records: &[&Value], next: Option<&str>) -> Value {
    let mut body = json!({"result": {"records": records}});
    if let Some(next) = next {
        body["result"]["continuation"] = json!(next);
    }
    body
}

/// The lists a window read again, each call left on its way until the test
/// answers it.
struct Lists(Asked);

impl Lists {
    /// Lets `w` read its list through a recorder, declaring what the app's
    /// list declares.
    fn on(w: &mut Fleet) -> Self {
        Self::declaring(w, None)
    }

    /// The same, declaring only [`HIDING`] whatever the app's list declares.
    fn hiding(w: &mut Fleet) -> Self {
        Self::declaring(w, Some(HIDING.to_vec()))
    }

    fn declaring(w: &mut Fleet, features: Option<Vec<&'static str>>) -> Self {
        let log = Rc::new(RefCell::new(Vec::new()));
        let seen = log.clone();
        w.update(move |s| {
            // Only an Alfonso in the account declares the shared answers.
            s.data.approval_keys.settings.test_account(true);
            s.panes.ask_dialog.fleet_list_wire = Some(Rc::new(move |op, body| {
                assert_eq!(op, Op::ConsentList, "only a list is read");
                let (reply, answer) = tokio::sync::oneshot::channel();
                let body: Value = serde_json::from_slice(&body).unwrap();
                assert_eq!(body["method"], "consent.list_pending");
                seen.borrow_mut()
                    .push((body["params"].clone(), Some(reply)));
                answer
            }));
            s.panes.ask_dialog.fleet_readbacks.declaring = features;
        });
        Self(log)
    }

    /// The parameters of every page asked for, in order.
    fn asked(&self) -> Vec<Value> {
        self.0
            .borrow()
            .iter()
            .map(|(params, _)| params.clone())
            .collect()
    }

    /// Answers the page on its way with `reply`.
    fn reply(&self, w: &mut Fleet, reply: Result<Value, CallError>) {
        let sender = self
            .0
            .borrow_mut()
            .iter_mut()
            .rev()
            .find_map(|(_, reply)| reply.take())
            .expect("a page on its way");
        let _ = sender.send(reply.map(|body| serde_json::to_vec(&body).unwrap()));
        w.update(|_| {});
    }
}

fn listed(w: &Fleet) -> Option<Card> {
    w.rt.state.data.approvals.cards.get(&w.id).cloned()
}

fn open(w: &Fleet) -> bool {
    matches!(&*w.rt.state.windows.first().dialog, Some(Dialog::Ask(opened)) if opened.id == w.id)
}

fn over(w: &Fleet) -> Option<String> {
    match &*w.rt.state.windows.first().dialog {
        Some(Dialog::Ask(opened)) => opened.exchange.over.clone(),
        _ => None,
    }
}

/// How many Declines are held for a read of their list to tell.
fn unresolved(w: &Fleet) -> usize {
    w.rt.state.panes.ask_dialog.fleet_unresolved.iter().count()
}

/// What this computer's approval watch delivers after a reread: `pages`,
/// in order, over the connection at `epoch`, from the consumer the app has.
fn listing(w: &mut Fleet, epoch: u64, pages: &[Value]) {
    let pages: Vec<Vec<u8>> = pages
        .iter()
        .map(|page| serde_json::to_vec(page).unwrap())
        .collect();
    w.update(move |s| {
        let pages: Vec<&[u8]> = pages.iter().map(Vec::as_slice).collect();
        let delivery = WatchDelivery::listed_for_tests(&pages, Some(epoch)).unwrap();
        s.data.apply_approvals_here(delivery, Some(epoch));
    });
}

/// What the watch delivers when it was lost (`id` none), or when what it
/// said about card `id` couldn't be read.
fn retired(s: &mut App, id: Option<&str>) {
    let delivery = WatchDelivery::retired_for_tests(id, Some(EPOCH));
    s.data.apply_approvals_here(delivery, Some(EPOCH));
}

/// Readies Decline, then makes `change` and presses it at once, before the
/// window can draw the change.
fn decline_after(w: &mut Fleet, change: impl FnOnce(&mut App) + 'static) {
    w.press("2");
    w.rt.update(move |s, tx| {
        change(s);
        send::option_pressed(s, 1, Press::Direct, tx);
    });
    settle(&mut w.rt, 3);
}

/* ------------------------------------------- what makes a card stand */

/// Losing this computer's approval watch, even on the same connection,
/// leaves the card shown with neither action. An Allow and a Decline drawn
/// before the loss each spend their own gate operation and send nothing.
/// A complete new listing with unchanged bytes serves the card again, and
/// then a fresh press acts.
#[test]
fn a_lost_watch_leaves_the_card_shown_with_no_answer_until_a_new_listing() {
    let _on = fleet_secret_card::allow_for_tests();
    let record = served(V4);
    let card = card_of(&record);
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    assert!(w.allow_drawn() && w.decline_drawn());
    crate::gate::take_authorized();
    w.press_after(|s| retired(s, None));
    assert_eq!(
        crate::gate::take_authorized(),
        [answering("el_1", fleet_secret_card::ALLOW)]
    );
    assert_eq!((w.handoffs(), w.vault_calls.get()), (0, 0));
    assert_eq!(listed(&w), Some(card.clone()), "still shown");
    assert!(!w.allow_drawn() && !w.decline_drawn());
    // The watch is lost again after a listing, and a Decline was drawn.
    listing(&mut w, EPOCH, &[page(&[&record], None)]);
    assert!(w.decline_drawn());
    decline_after(&mut w, |s| retired(s, None));
    assert!(w.sent().is_empty(), "the stale Decline");
    assert!(!w.allow_drawn() && !w.decline_drawn());
    // Served again by a complete new listing with the same bytes.
    listing(&mut w, EPOCH, &[page(&[&record], None)]);
    assert!(w.allow_drawn() && w.decline_drawn());
    w.press("1");
    assert_eq!((w.handoffs(), w.commits()), (1, 1));
}

/// What the watch couldn't read about one card takes only that card's
/// standing; another card's leaves it as it was.
#[test]
fn retiring_one_card_leaves_the_others_standing() {
    let card = card_of(&served(V4));
    let mut w = Fleet::open(&card, None, |_| {});
    w.update(|s| retired(s, Some("el_9")));
    assert!(w.decline_drawn(), "another card's");
    w.update(|s| retired(s, Some("el_1")));
    assert!(!w.decline_drawn() && listed(&w).is_some());
    w.update(|s| retired(s, None));
    listing(&mut w, EPOCH, &[page(&[&served(V4)], None)]);
    w.declines();
}

/// A listing delivered over an older connection, or by a consumer that is
/// gone, serves nothing: the card is shown with neither action. After a
/// reconnect, M and the home read again over the new connection don't make
/// the card stand; only its listing over that connection does.
#[test]
fn only_a_listing_over_the_current_connection_serves_the_card() {
    let _on = fleet_secret_card::allow_for_tests();
    let record = served(V4);
    let card = card_of(&record);
    let next = EPOCH + 1;
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    w.update(|s| retired(s, None));
    let pages = vec![serde_json::to_vec(&page(&[&record], None)).unwrap()];
    let late = pages.clone();
    w.update(move |s| {
        let pages: Vec<&[u8]> = late.iter().map(Vec::as_slice).collect();
        let old = WatchDelivery::listed_for_tests(&pages, Some(EPOCH - 1)).unwrap();
        s.data.apply_approvals_here(old, Some(EPOCH));
        let gone = WatchDelivery::listed_for_tests(&pages, Some(EPOCH)).unwrap();
        s.data.apply_approvals_here(gone, None);
    });
    assert!(listed(&w).is_some() && !w.allow_drawn() && !w.decline_drawn());
    listing(&mut w, EPOCH, &[page(&[&record], None)]);
    assert!(w.allow_drawn());
    // A reconnect with M, and the home read again, on the new connection.
    w.update(move |s| connected(s, next, Some(M)));
    assert_eq!(w.home_reads.get(), 2);
    assert!(
        !w.allow_drawn() && !w.decline_drawn(),
        "listed over the old"
    );
    listing(&mut w, EPOCH, &[page(&[&record], None)]);
    assert!(!w.allow_drawn(), "a delivery from before the reconnect");
    listing(&mut w, next, &[page(&[&record], None)]);
    assert!(w.allow_drawn() && w.decline_drawn());
    w.press("1");
    assert_eq!(w.handoffs(), 1);
}

/// One listing that holds the card twice, the second record on a later
/// page, is no observation of either: neither action is drawn, presses
/// drawn before it act on nothing, and a delayed grant takes no choice. A
/// listing that holds it once serves it again.
#[test]
fn a_card_listed_twice_takes_no_answer_from_either_record() {
    let _on = fleet_secret_card::allow_for_tests();
    let (v4, flat) = (served("v4-get.json"), served(FLAT));
    assert_eq!(
        (&v4["elicitationId"], v4.get("round")),
        (&flat["elicitationId"], flat.get("round"))
    );
    // The two recordings, on one list: the card stays shown, as the later
    // record, and takes no Decline.
    let mut w = Fleet::open(&card_of(&v4), None, |_| {});
    assert!(w.decline_drawn());
    let twice = [page(&[&v4], Some("two")), page(&[&flat], None)];
    listing(&mut w, EPOCH, &twice);
    assert_eq!(listed(&w), Some(card_of(&flat)));
    assert!(!w.decline_drawn());
    w.press("2");
    w.press("2");
    assert!(w.sent().is_empty());
    listing(&mut w, EPOCH, &[page(&[&v4], None)]);
    w.declines();

    // The trusted local card, its flat twin listed after it under the same
    // id: drawn before, its Allow acts on nothing.
    let local = served(V4);
    let mut twin = flat.clone();
    twin["elicitationId"] = local["elicitationId"].clone();
    let twice = [page(&[&local], Some("two")), page(&[&twin], None)];
    let mut w = Fleet::open(&card_of(&local), Some(fleet_home(F)), trusted);
    crate::gate::take_authorized();
    let pages: Vec<Vec<u8>> = twice
        .iter()
        .map(|page| serde_json::to_vec(page).unwrap())
        .collect();
    w.press_after(move |s| {
        let pages: Vec<&[u8]> = pages.iter().map(Vec::as_slice).collect();
        let delivery = WatchDelivery::listed_for_tests(&pages, Some(EPOCH)).unwrap();
        s.data.apply_approvals_here(delivery, Some(EPOCH));
    });
    // The later record was never in sight, so the gate refuses the press.
    assert!(crate::gate::take_authorized().is_empty());
    assert_eq!((w.handoffs(), w.vault_calls.get()), (0, 0));
    assert!(!w.allow_drawn() && !w.decline_drawn());

    // Listed twice while the commit is on its way: the grant takes no
    // choice, and nothing is offered after it.
    let mut w = Fleet::open(&card_of(&local), Some(fleet_home(F)), trusted);
    w.press("1");
    listing(&mut w, EPOCH, &twice);
    w.answer(Ok(granted(V4_REQUEST)));
    assert!(w.choices().is_empty());
    assert_eq!(w.says(), Some(holds("")));
    w.sends_nothing_more("after the grant");

    // Listed twice before a refused commit comes back: the card can't be
    // shown still waiting, so its one Decline isn't offered until a
    // listing holds it once.
    let mut w = Fleet::open(&card_of(&local), Some(fleet_home(F)), trusted);
    w.press("1");
    listing(&mut w, EPOCH, &twice);
    w.answer(Ok(
        json!({"result": {"results": [{"request_id": V4_REQUEST, "outcome": "refused", "code": "superseded"}]}}),
    ));
    assert!(!w.allow_drawn() && !w.decline_drawn());
    w.sends_nothing_more("listed twice");
    listing(&mut w, EPOCH, &[page(&[&local], None)]);
    assert!(!w.allow_drawn() && w.decline_drawn());
    w.declines();
    assert_eq!(w.commits(), 1);
}

/// Two marked cards that can't be read, under the same id and round and
/// for the same reason, but filing different items: a Decline drawn from
/// the first sends nothing once the second replaced it, a fresh one sends
/// the fleet Decline, and a Decline of the first whose reply was lost is
/// read back without settling the second.
#[test]
fn a_replaced_unreadable_card_takes_only_a_fresh_decline() {
    let _on = fleet_secret_card::allow_for_tests();
    let unreadable = |mut record: Value| {
        record["elicitationId"] = json!("el_1");
        record["secretUse"]["computer"]
            .as_object_mut()
            .unwrap()
            .remove("clash");
        record
    };
    let (first, second) = (unreadable(served(V4)), unreadable(served(FLAT)));
    let (a, b) = (
        consent::card(&first).unwrap(),
        consent::card(&second).unwrap(),
    );
    assert_eq!((&a.id, a.round), (&b.id, b.round));
    let error = |card: &Card| card.vault.clone().and_then(Result::err);
    assert!(error(&a).is_some() && error(&a) == error(&b));
    assert_ne!(a.fleet, b.fleet);

    let mut w = Fleet::open(&a, None, |_| {});
    let replacement = b.clone();
    decline_after(&mut w, move |s| {
        listed_here(s, Update::Changed(Box::new(replacement)));
    });
    assert!(w.sent().is_empty(), "the stale Decline");
    w.declines();

    let mut w = Fleet::open(&a, None, |_| {});
    let lists = Lists::on(&mut w);
    w.declines();
    let replacement = b.clone();
    w.update(move |s| listed_here(s, Update::Changed(Box::new(replacement))));
    w.lose();
    assert_eq!(lists.asked().len(), 1);
    lists.reply(&mut w, Ok(page(&[&second], None)));
    assert_eq!(listed(&w), Some(b));
    assert!(open(&w) && over(&w).is_none() && w.says().is_none());
    assert_eq!(unresolved(&w), 1, "another filing tells nothing");
    w.sends_nothing_more("on the replacement");
    assert_eq!(w.sent().len(), 1);
}

/* -------------------------------------------- reading the list again */

/// A Decline whose reply was lost is followed by one read of the card's
/// own list. Before this app asked for fleet cards to be listed, that list
/// hid them: even read whole and empty, as the older reader's recording is,
/// it tells nothing. The Decline stays held, nothing is offered or sent
/// again, and no second read follows. So it is with the app's answers to
/// fleet cards switched off, and with a read that left the feature out
/// while they are on.
#[test]
fn a_lost_decline_is_read_back_once_and_a_list_hiding_fleet_cards_tells_nothing() {
    let card = card_of(&served(V4));
    for on in [false, true] {
        let _set = fleet_secret_card::switched_for_tests(on);
        let mut w = Fleet::open(&card, None, |_| {});
        let lists = if on {
            Lists::hiding(&mut w)
        } else {
            Lists::on(&mut w)
        };
        w.declines();
        w.lose();
        assert_eq!(
            lists.asked(),
            [json!({"clientFeatures": HIDING})],
            "on {on}"
        );
        let older = recording("older-reader-list.json")["reply"].clone();
        assert_eq!(older["result"]["records"], json!([]));
        lists.reply(&mut w, Ok(older));
        assert!(listed(&w).is_some() && open(&w), "on {on}");
        assert_eq!((over(&w), w.says()), (None, None), "on {on}");
        assert_eq!(unresolved(&w), 1, "on {on}");
        w.sends_nothing_more("after a read that told nothing");
        assert_eq!((w.sent().len(), lists.asked().len()), (1, 1), "on {on}");
    }
}

/// The same read once the app answers fleet cards declares the envelope's
/// feature too: the same empty list shows the filing gone, so the dialog
/// says it no longer waits; the filing listed once, unchanged, shows it
/// still waiting, and nothing changes on the card. Either way the Decline
/// is let go, and nothing is offered or sent again.
#[test]
fn a_list_declaring_the_envelope_tells_a_lost_declines_filing_gone_or_waiting() {
    let _on = fleet_secret_card::allow_for_tests();
    let record = served(V4);
    let card = card_of(&record);
    let mut w = Fleet::open(&card, None, |_| {});
    let lists = Lists::on(&mut w);
    w.declines();
    w.lose();
    assert_eq!(lists.asked(), [json!({"clientFeatures": DECLARING})]);
    lists.reply(
        &mut w,
        Ok(recording("older-reader-list.json")["reply"].clone()),
    );
    assert!(listed(&w).is_none() && over(&w).is_some(), "gone");
    assert_eq!(unresolved(&w), 0);
    assert_eq!(w.sent().len(), 1);

    let mut w = Fleet::open(&card, None, |_| {});
    let lists = Lists::on(&mut w);
    w.declines();
    w.lose();
    lists.reply(&mut w, Ok(page(&[&record], None)));
    assert!(open(&w) && listed(&w).is_some());
    assert_eq!((over(&w), w.says(), unresolved(&w)), (None, None, 0));
    assert!(!w.decline_drawn());
    w.sends_nothing_more("still waiting");
    assert_eq!((w.sent().len(), lists.asked().len()), (1, 1));
}

/// A commit whose reply was lost, and a choice after a grant whose reply
/// was lost, are each read back once: a list that hides fleet cards tells
/// nothing, and a list declaring the envelope tells the filing gone or
/// waiting. If the commit was lost, only the card's own status can tell why
/// the filing is gone. No second commit, choice or Decline ever follows.
#[test]
fn a_lost_commit_or_choice_is_read_back_and_never_sent_again() {
    let _on = fleet_secret_card::allow_for_tests();
    let record = served(V4);
    let card = card_of(&record);
    for declaring in [false, true] {
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        let lists = if declaring {
            Lists::on(&mut w)
        } else {
            Lists::hiding(&mut w)
        };
        w.press("1");
        w.lose();
        let features = if declaring {
            json!(DECLARING)
        } else {
            json!(HIDING)
        };
        assert_eq!(lists.asked(), [json!({"clientFeatures": features})]);
        lists.reply(&mut w, Ok(page(&[], None)));
        assert_eq!(
            (listed(&w).is_none(), over(&w).is_some()),
            (declaring, false),
            "gone only from a list declaring the envelope"
        );
        if declaring {
            assert!(w.reads(alfonso_core::vault_view::LOOK_IN_PERMISSIONS));
        }
        w.sends_nothing_more("after a lost commit");
        assert_eq!((w.commits(), w.choices().len()), (1, 0));
    }
    let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
    let lists = Lists::on(&mut w);
    w.press("1");
    w.answer(Ok(granted(V4_REQUEST)));
    assert_eq!(w.choices().len(), 1);
    w.lose();
    lists.reply(&mut w, Ok(page(&[&record], None)));
    assert!(open(&w) && listed(&w).is_some(), "still waiting");
    w.sends_nothing_more("after a lost choice");
    assert_eq!((w.commits(), w.choices().len()), (1, 1));
}

/// Another filing took the card's id while its Decline, its commit or its
/// choice was on its way, and what came back proves nothing. The card's
/// list, read back with the envelope's feature declared and empty, would
/// show the first filing gone; the card listed now is not that filing, so
/// it stays, the dialog stays on it, and nothing more is sent for either.
#[test]
fn a_doubtful_answer_never_clears_a_card_that_replaced_its_filing() {
    let _on = fleet_secret_card::allow_for_tests();
    let record = served(V4);
    let card = card_of(&record);
    let mut other = record.clone();
    other["noAnswer"] = json!("If nobody answers, the key stays unused.");
    let replacement = card_of(&other);
    assert_eq!((&replacement.id, replacement.round), (&card.id, card.round));
    for step in ["a Decline", "a commit", "a choice"] {
        let mut w = Fleet::open(&card, Some(fleet_home(F)), trusted);
        let lists = Lists::on(&mut w);
        match step {
            "a Decline" => w.declines(),
            "a commit" => w.press("1"),
            _ => {
                w.press("1");
                w.answer(Ok(granted(V4_REQUEST)));
                assert_eq!(w.choices().len(), 1);
            }
        }
        let changed = replacement.clone();
        w.update(move |s| listed_here(s, Update::Changed(Box::new(changed))));
        w.answer(Ok(json!({"result": {"ok": true}})));
        assert_eq!(
            lists.asked(),
            [json!({"clientFeatures": DECLARING})],
            "{step}"
        );
        lists.reply(&mut w, Ok(page(&[], None)));
        assert_eq!(listed(&w), Some(replacement.clone()), "{step}: cleared");
        assert!(open(&w) && over(&w).is_none(), "{step}");
        w.sends_nothing_more(step);
        assert_eq!(lists.asked().len(), 1, "{step}: read again");
    }
}

/// The read keeps to the route the Decline went over and to a list it can
/// read whole. Page by page it asks with the continuation it was given; a
/// changed connection between pages or before the last page lands, the
/// card on a later page again, a repeated continuation, and another filing
/// under the id each end it knowing nothing: the dialog stays, the Decline
/// stays held, and nothing more is read or sent. A read with none of these
/// shows the filing gone.
#[test]
fn the_read_keeps_to_its_route_and_its_pages() {
    let _on = fleet_secret_card::allow_for_tests();
    let record = served(V4);
    let card = card_of(&record);
    let mut other = served(FLAT);
    other["elicitationId"] = record["elicitationId"].clone();
    type Step = Box<dyn Fn(&mut Fleet, &Lists)>;
    let reconnect = |w: &mut Fleet| w.update(|s| connected(s, EPOCH + 1, None));
    let cases: [(&str, Step, usize); 6] = [
        (
            "nothing wrong",
            Box::new(|w, lists| {
                lists.reply(w, Ok(page(&[], Some("two"))));
                lists.reply(w, Ok(page(&[], None)));
            }),
            2,
        ),
        (
            "a new connection between pages",
            Box::new(move |w, lists| {
                lists.reply(w, Ok(page(&[], Some("two"))));
                reconnect(w);
                lists.reply(w, Ok(page(&[], None)));
            }),
            2,
        ),
        (
            "a new connection before the last page lands",
            Box::new(move |w, lists| {
                reconnect(w);
                lists.reply(w, Ok(page(&[], None)));
            }),
            1,
        ),
        (
            "the card again on a later page",
            Box::new(move |w, lists| {
                let record = served(V4);
                lists.reply(w, Ok(page(&[&record], Some("two"))));
                lists.reply(w, Ok(page(&[&record], None)));
            }),
            2,
        ),
        (
            "a repeated continuation",
            Box::new(|w, lists| {
                lists.reply(w, Ok(page(&[], Some("a"))));
                lists.reply(w, Ok(page(&[], Some("a"))));
            }),
            2,
        ),
        (
            "another filing under the id",
            Box::new(move |w, lists| lists.reply(w, Ok(page(&[&other], None)))),
            1,
        ),
    ];
    for (why, step, pages) in cases {
        let mut w = Fleet::open(&card, None, |_| {});
        let lists = Lists::on(&mut w);
        w.declines();
        w.lose();
        step(&mut w, &lists);
        let asked = lists.asked();
        assert_eq!(asked.len(), pages, "{why}");
        if pages == 2 && why != "a repeated continuation" {
            assert_eq!(
                asked[1],
                json!({"clientFeatures": DECLARING, "continuation": asked[1]["continuation"]}),
                "{why}"
            );
        }
        if why == "nothing wrong" {
            assert_eq!(asked[1]["continuation"], "two");
            assert!(listed(&w).is_none() && over(&w).is_some(), "{why}: gone");
            continue;
        }
        assert!(
            open(&w) && listed(&w).is_some() && over(&w).is_none(),
            "{why}"
        );
        assert_eq!(unresolved(&w), 1, "{why}");
        w.sends_nothing_more(why);
        assert_eq!((w.sent().len(), lists.asked().len()), (1, pages), "{why}");
    }
}
