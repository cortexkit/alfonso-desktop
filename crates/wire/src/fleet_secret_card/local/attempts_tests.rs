//! The app-wide record of each fleet filing's Allow and Decline on this
//! computer's list: what each outcome of the vault's commit and of the one
//! choice lets a later press do, in any window.

use std::time::Duration as Wait;

use serde_json::{Value, json};

use super::replies::{Chosen, Committed};
use super::{Again, AttemptKey, Attempts, Facts, Review, Serving, UNPROVEN, review};
use crate::approvals_under_way::disk::Disk;
use crate::fleet_secret_card::allow_for_tests;
use crate::fleet_secret_card::samples::{card as card_of, changed, record};
use crate::wire::Op;
use crate::wire::consent::{Approvals, Card, Update};
use crate::wire::vault_answer::Stopped;
use crate::wire::vault_approval::Duration::{Once, Session};
use crate::wire::vault_cards::ConfirmationRefusal;
use crate::wire::vault_cards::home::{self, Home};

const M: &str = "22222222222222222222222222222222";
const F: &str = "11111111111111111111111111111111";
const SERVING: Serving = Serving {
    epoch: 7,
    list: 3,
    home: 1,
};

fn fleet_home() -> Home {
    home::decode(
        format!(r#"{{"result":{{"mode":"fleet","home":true,"home_member_id":null,"desktop_approval":{{"mode":"confirm","device_fingerprint":"{F}"}}}}}}"#)
            .as_bytes(),
    )
    .unwrap()
}

fn shell() -> Value {
    record("local-desktop-v4-get.json")
}

/// A minute after the card was filed.
fn at(card: &Card) -> i64 {
    card.created_at + 60_000
}

fn reviewed(card: &Card, duration: crate::wire::vault_approval::Duration) -> Review {
    let home = fleet_home();
    let facts = Facts {
        machine: Some(M),
        collides: false,
        home: Some(&home),
        duration: Some(duration),
        serving: SERVING,
    };
    review(card, &facts, at(card)).unwrap()
}

/// A store holding one commit handed on by "window A" for the served card.
fn committing() -> (Attempts<&'static str>, Card, Review) {
    let card = card_of(&shell());
    let drawn = reviewed(&card, Once);
    let mut held = Attempts::default();
    let handoff = drawn.clone().issue(at(&card)).unwrap();
    held.hand_on("window A", handoff, at(&card)).unwrap();
    (held, card, drawn)
}

fn cancelled(retry_at_ms: Option<i64>) -> Committed {
    Committed::Cancelled {
        refusal: ConfirmationRefusal::Declined {
            reason: "backoff",
            retry_after_ms: retry_at_ms.map(|_| 500),
        },
        retry_at_ms,
    }
}

/// The service gives the person 290 seconds to confirm, and the vault answers
/// only after that. A commit given up sooner would show an approval that
/// counts as lost.
#[tokio::test]
async fn a_commit_waits_as_long_as_the_person_may_take_to_confirm() {
    let _on = allow_for_tests();
    let (held, _, drawn) = committing();
    let commit = held.commit(&drawn.key()).unwrap();
    let mut given = None;
    let reply = commit
        .send(|op, _, options| {
            given = Some((op, options.timeout));
            async { Ok(b"{}".to_vec()) }
        })
        .await;
    assert!(reply.is_ok());
    let (op, timeout) = given.unwrap();
    assert_eq!(op, Op::VaultSecretApprove);
    assert!(timeout > Wait::from_secs(290), "{timeout:?}");
}

/// While a commit is on its way nothing else starts for the filing in any
/// window: no second Allow, and no Decline, whether M is known or not.
#[test]
fn a_commit_on_its_way_holds_the_filing_against_allow_and_decline() {
    let _on = allow_for_tests();
    let (held, card, drawn) = committing();
    let now = at(&card);
    assert!(!held.free(&drawn.key(), now));
    assert!(!held.shows_allow(&drawn.key()));
    for machine in [Some(M), None] {
        let key = AttemptKey::decline(&card, machine).unwrap();
        assert!(!held.declines(&key), "{machine:?}");
    }
    assert!(held.granted(&drawn.key()).is_none());
    // Another card, or another round of this one, is another filing.
    let mut later = shell();
    later["round"] = json!(1);
    let later = card_of(&later);
    let key = AttemptKey::decline(&later, None).unwrap();
    assert!(held.declines(&key));
}

/// A grant is final at once: no second commit ever, its one choice only
/// for the review it was made from while that is still open, and the
/// choice is the card's Allow with both fleet features, nothing else.
#[test]
fn a_grant_takes_one_choice_and_never_a_second_commit() {
    let _on = allow_for_tests();
    let (mut held, card, drawn) = committing();
    let key = drawn.key();
    let now = at(&card);
    assert!(held.committed(&key, &Committed::Granted));
    assert_eq!(held.owner(&key), Some(&"window A"));
    assert!(!held.committed(&key, &Committed::Granted), "once");
    assert!(!held.free(&key, now), "no second commit");
    assert!(held.granted(&key).is_some());
    // Not for another review: another duration, or the same seen anew.
    assert!(held.choose(&key, &reviewed(&card, Session), now).is_none());
    let expires = card.expires_at.unwrap();
    assert!(
        held.choose(&key, &drawn, expires).is_none(),
        "at the deadline"
    );
    let request = held.choose(&key, &drawn, expires - 1).unwrap();
    let sent: Value = serde_json::from_slice(request.body()).unwrap();
    let recorded = crate::fleet_secret_card::samples::recording(
        crate::fleet_secret_card::samples::V19,
        "local-desktop-v4-allow.json",
    );
    assert_eq!(sent["params"], recorded["params"]);
    assert_eq!((request.id(), request.choice()), ("el_1", "allow"));
    assert!(request.timeout() < Wait::from_secs(300));
    assert!(held.choose(&key, &drawn, now).is_none(), "one choice");
    assert!(!held.declines(&AttemptKey::decline(&card, Some(M)).unwrap()));
    assert!(held.chose(&key, &Chosen::Taken, ""));
    assert!(held.choose(&key, &drawn, now).is_none());
    assert!(!held.free(&key, now));
    for machine in [Some(M), None] {
        let decline = AttemptKey::decline(&card, machine).unwrap();
        assert!(!held.declines(&decline), "after the choice");
    }
}

/// While no answer is known to have arrived the grant stands without one,
/// whatever became of the choice: no Decline, which would say "no access"
/// beside it, and no second commit, but the same choice again on a press.
#[test]
fn after_a_grant_only_the_same_choice_goes_until_approvals_took_it() {
    let _on = allow_for_tests();
    for outcome in [
        Chosen::NotSent,
        Chosen::Unproven,
        Chosen::Refused("No.".into()),
    ] {
        let (mut held, card, drawn) = committing();
        let key = drawn.key();
        let now = at(&card);
        assert!(held.again(&card, 7).is_none(), "the commit is on its way");
        held.committed(&key, &Committed::Granted);
        let first = held.choose(&key, &drawn, now).unwrap();
        assert!(held.again(&card, 7).is_none(), "the choice is on its way");
        assert!(held.chose(&key, &outcome, "Why."));
        assert_eq!(
            held.stopped(&card).unwrap().1,
            &Stopped::Unanswered("Why.".into())
        );
        assert_eq!(held.allowed(&card.id, 0), outcome != Chosen::NotSent);
        assert!(!held.free(&key, now) && !held.shows_allow(&key));
        for machine in [Some(M), None] {
            let decline = AttemptKey::decline(&card, machine).unwrap();
            assert!(!held.decline(&decline), "{outcome:?}");
        }
        let replaced = card_of(&changed(&shell(), |s| {
            s["durations"] = json!(["once"]);
        }));
        assert_eq!(replaced.id, card.id);
        assert!(held.stopped(&replaced).is_none() && held.again(&replaced, 8).is_none());
        let Some(Again::Choice(again, request)) = held.again(&card, 8) else {
            panic!("the choice goes again");
        };
        assert_eq!(again, key);
        assert_eq!(request.body(), first.body());
        assert_eq!(held.went_over(&key).unwrap().1, 8);
        assert!(held.chose(&key, &Chosen::Taken, ""));
        assert!(held.stopped(&card).is_none() && held.again(&card, 8).is_none());
        assert!(held.allowed(&card.id, 0));
    }
}

/// A well-formed refusal of the one request ends this Allow: no new Allow,
/// but one Decline. A check the person turned down frees the filing for a
/// new press, once any wait it asked for is over, and Decline meanwhile.
/// A commit that never left frees it at once. After anything else only the
/// same commit goes, never a Decline.
#[test]
fn each_commit_outcome_frees_only_what_it_may() {
    let _on = allow_for_tests();
    let decline_after = |outcome: Committed| {
        let (mut held, card, drawn) = committing();
        held.committed(&drawn.key(), &outcome);
        (held, card, drawn)
    };
    let (held, card, drawn) = decline_after(Committed::Refused);
    let now = at(&card);
    assert!(!held.free(&drawn.key(), now + 1_000_000));
    assert!(!held.shows_allow(&drawn.key()));
    assert!(held.declines(&AttemptKey::decline(&card, None).unwrap()));

    let (held, card, drawn) = decline_after(cancelled(Some(2_500)));
    assert!(!held.free(&drawn.key(), 2_499));
    assert!(held.shows_allow(&drawn.key()), "drawn, refused until then");
    assert!(held.free(&drawn.key(), 2_500));
    assert!(held.declines(&AttemptKey::decline(&card, Some(M)).unwrap()));

    for outcome in [cancelled(None), Committed::NotSent] {
        let (held, card, drawn) = decline_after(outcome.clone());
        assert!(held.free(&drawn.key(), at(&card)), "{outcome:?}");
        assert!(held.declines(&AttemptKey::decline(&card, None).unwrap()));
    }

    let (mut held, card, drawn) = decline_after(Committed::Uncertain);
    assert!(!held.free(&drawn.key(), now + 1_000_000));
    assert!(!held.shows_allow(&drawn.key()));
    for machine in [Some(M), None] {
        let key = AttemptKey::decline(&card, machine).unwrap();
        assert!(!held.decline(&key), "nothing more, Decline included");
    }
    assert!(held.granted(&drawn.key()).is_none());
    assert_eq!(held.stopped(&card).unwrap().1, &Stopped::Unconfirmed);
    let Some(Again::Commit(key)) = held.again(&card, 9) else {
        panic!("the same commit goes again");
    };
    assert_eq!(key, drawn.key());
    assert!(held.again(&card, 9).is_none(), "one at a time");
    let handoff = held.commit_of(&key).unwrap();
    assert_eq!(handoff.issued_at_ms(), at(&card), "the very same envelope");
}

/// What a commit sent again proves. One that never left says nothing of the
/// one before, on the wire or without a connection. The vault's own
/// `approval_invalid` for it proves that nothing was ever granted, so the card
/// is as before the first press; the first time it is an ordinary refusal.
#[test]
fn a_commit_sent_again_proves_nothing_until_the_vault_speaks() {
    let _on = allow_for_tests();
    let late = |id: &str| {
        let rows = json!([{"request_id": id, "outcome": "refused", "code": "approval_invalid"}]);
        Ok(serde_json::to_vec(&json!({"result": {"results": rows}})).unwrap())
    };
    let (mut held, card, drawn) = committing();
    let key = drawn.key();
    let first = held.commit_returned(&key, &late(drawn.request_id()), at(&card));
    assert_eq!(first, Some(Committed::Refused));

    let disk = Disk::default();
    let (mut held, card, drawn) = committing_on(&disk);
    held.committed(&key, &Committed::Uncertain);
    held.again(&card, 7).unwrap();
    let unsent = Err(crate::wire::no_link());
    let second = held.commit_returned(&key, &unsent, at(&card));
    assert_eq!(second, Some(Committed::Uncertain));
    held.again(&card, 7).unwrap();
    held.release(&key);
    assert!(!held.shows_allow(&key), "still held without a connection");
    assert_eq!(disk.entries().len(), 1);
    held.again(&card, 7).unwrap();
    let third = held.commit_returned(&key, &late(drawn.request_id()), at(&card));
    assert_eq!(third, Some(Committed::TooLate));
    assert!(held.free(&key, at(&card)) && held.stopped(&card).is_none());
    assert!(held.declines(&AttemptKey::decline(&card, Some(M)).unwrap()));
    assert!(disk.entries().is_empty());
}

fn committing_on(disk: &Disk) -> (Attempts<&'static str>, Card, Review) {
    let card = card_of(&shell());
    let drawn = reviewed(&card, Once);
    let mut held = Attempts::default();
    held.keep_in(disk.start(0));
    let handoff = drawn.clone().issue(at(&card)).unwrap();
    held.hand_on("window A", handoff, at(&card)).unwrap();
    (held, card, drawn)
}

fn listing(card: &Card) -> Approvals {
    let mut approvals = Approvals::default();
    approvals.apply(Update::All(vec![card.clone()]));
    approvals
}

/// The app that starts from `disk` with `card` on this computer's list.
fn started(disk: &Disk, card: &Card) -> (Attempts<&'static str>, bool) {
    let mut held = Attempts::default();
    held.keep_in(disk.start(0));
    let back = held.take_back(&listing(card));
    (held, back)
}

/// Closed while the vault was asked, the next start offers the same commit
/// again; closed after its yes, the choice alone. Neither belongs to a window,
/// and both hold the filing whatever machine id this computer reports.
#[test]
fn an_allow_under_way_comes_back_after_a_start() {
    let _on = allow_for_tests();
    let disk = Disk::default();
    let (held, card, drawn) = committing_on(&disk);
    assert_eq!(disk.stages(), [("fleet".into(), "asked".into())]);
    let sent = held
        .commit_of(&drawn.key())
        .unwrap()
        .request()
        .params
        .clone();
    drop(held);

    let (mut held, back) = started(&disk, &card);
    assert!(back);
    assert_eq!(held.stopped(&card).unwrap().1, &Stopped::Unconfirmed);
    assert!(!held.shows_allow(&drawn.key()));
    for machine in [Some(M), None] {
        assert!(!held.declines(&AttemptKey::decline(&card, machine).unwrap()));
    }
    let Some(Again::Commit(key)) = held.again(&card, 7) else {
        panic!("the commit goes again");
    };
    assert_eq!(held.owner(&key), None);
    assert_eq!(held.commit_of(&key).unwrap().request().params, sent);
    let granted = json!({"results": [{"request_id": drawn.request_id(), "outcome": "granted"}]});
    let granted = Ok(serde_json::to_vec(&granted).unwrap());
    // The task that sent it notes the grant before any window takes it.
    held.commit(&key).unwrap().returned(&granted);
    assert_eq!(disk.stages(), [("fleet".into(), "granted".into())]);
    drop(held);

    let (mut held, back) = started(&disk, &card);
    assert!(back);
    assert_eq!(
        held.stopped(&card).unwrap().1,
        &Stopped::Unanswered(UNPROVEN.into())
    );
    let Some(Again::Choice(key, request)) = held.again(&card, 7) else {
        panic!("only the choice goes");
    };
    let recorded = crate::fleet_secret_card::samples::recording(
        crate::fleet_secret_card::samples::V19,
        "local-desktop-v4-allow.json",
    );
    let sent: Value = serde_json::from_slice(request.body()).unwrap();
    assert_eq!(sent["params"], recorded["params"]);
    held.chose(&key, &Chosen::Taken, "");
    assert!(disk.entries().is_empty(), "the answer arrived");
}

/// A changed card is a new one, with its own Allow and Decline, and the entry
/// waits. One planted for another request, or naming another answer, counts
/// for no card.
#[test]
fn an_entry_counts_only_for_its_own_unchanged_filing() {
    let _on = allow_for_tests();
    let disk = Disk::default();
    let (_, card, drawn) = committing_on(&disk);
    let kept = disk.entries().remove(0);
    let mut later = shell();
    later["round"] = json!(1);
    let changed = changed(&shell(), |s| s["durations"] = json!(["once"]));
    for other in [later, changed] {
        let other = card_of(&other);
        let (held, back) = started(&disk, &other);
        assert!(!back && held.stopped(&other).is_none());
        assert!(held.declines(&AttemptKey::decline(&other, Some(M)).unwrap()));
        assert!(held.free(&drawn.key(), at(&card)));
        assert_eq!(disk.entries().len(), 1, "it waits");
    }
    let with = |member: &str, value: Value| {
        let mut entry = kept.clone();
        entry[member] = value;
        entry
    };
    let request = kept["request"].as_str().unwrap();
    for planted in [
        with("choice", json!("decline")),
        with("duration", json!("session")),
        with("request", json!(request.replace("el_1", "el_2"))),
        with("operation", json!("secret_approve_signed")),
        with("computer", json!("51c3")),
    ] {
        disk.plant(std::slice::from_ref(&planted));
        assert!(!started(&disk, &card).1, "{planted}");
    }
    disk.plant(&[kept]);
    assert!(started(&disk, &card).1);
    let mut there = Approvals::default();
    there.apply_there("51c3", Update::All(vec![card.clone()]));
    let mut held = Attempts::<&str>::default();
    held.keep_in(disk.start(0));
    assert!(!held.take_back(&there), "a paired computer's list");
}

/// A Decline pressed while M isn't known stands for every M: it waits for
/// none, but excludes any Allow of the same card and round, and an Allow on
/// its way excludes it. Once handed on it holds the filing for good, even
/// when M arrives or the connection changes; one that never reached the
/// transport lets go.
#[test]
fn a_decline_without_m_arbitrates_against_every_allow_of_its_filing() {
    let _on = allow_for_tests();
    let card = card_of(&shell());
    let drawn = reviewed(&card, Once);
    let now = at(&card);
    let mut held = Attempts::<&str>::default();
    let unknown = AttemptKey::decline(&card, None).unwrap();
    assert!(held.decline(&unknown));
    assert!(!held.free(&drawn.key(), now), "M arriving later");
    let handoff = drawn.clone().issue(now).unwrap();
    assert!(held.hand_on("window B", handoff, now).is_err());
    assert!(!held.declines(&AttemptKey::decline(&card, Some(M)).unwrap()));
    held.undecline(&unknown);
    assert!(
        held.free(&drawn.key(), now),
        "never handed to the transport"
    );
    let handoff = drawn.clone().issue(now).unwrap();
    assert!(held.hand_on("window B", handoff, now).is_ok());
    assert!(!held.declines(&unknown), "an Allow on its way");
    // Another M's filing of the same card is another key, but a Decline
    // without M still meets it.
    let other = AttemptKey::decline(&card, Some(&"5".repeat(32))).unwrap();
    assert!(held.declines(&other));
}

/// The one choice on a card that asks for the person's check waits as long
/// as Approvals may take to check them inside the answer.
#[test]
fn a_choice_on_a_card_asking_for_presence_waits_for_approvals_check() {
    let _on = allow_for_tests();
    let mut record = shell();
    record["requirePresence"] = json!(true);
    let card = card_of(&record);
    let drawn = reviewed(&card, Once);
    let key = drawn.key();
    let mut held = Attempts::default();
    held.hand_on(
        "window A",
        drawn.clone().issue(at(&card)).unwrap(),
        at(&card),
    )
    .unwrap();
    held.committed(&key, &Committed::Granted);
    let request = held.choose(&key, &drawn, at(&card)).unwrap();
    assert_eq!(request.timeout(), Wait::from_secs(300));
    let sent: Value = serde_json::from_slice(request.body()).unwrap();
    assert_eq!(
        sent["params"],
        json!({
            "choiceId": "allow",
            "clientFeatures": ["secret-use-approval", "secret-use-envelope"],
            "elicitationId": "el_1",
        })
    );
}
