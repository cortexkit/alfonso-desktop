//! The app-wide record of each fleet filing's Allow and Decline on this
//! computer's list: what each outcome of the vault's commit and of the one
//! choice lets a later press do, in any window.

use std::time::Duration as Wait;

use serde_json::{Value, json};

use super::replies::Committed;
use super::{AttemptKey, Attempts, Facts, Review, Serving, review};
use crate::fleet_secret_card::allow_for_tests;
use crate::fleet_secret_card::samples::{card as card_of, changed, record};
use crate::wire::consent::Card;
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
        assert!(!held.declines(&key, &card), "{machine:?}");
    }
    assert!(held.granted(&drawn.key()).is_none());
    // Another card, or another round of this one, is another filing.
    let mut later = shell();
    later["round"] = json!(1);
    let later = card_of(&later);
    let key = AttemptKey::decline(&later, None).unwrap();
    assert!(held.declines(&key, &later));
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
    assert_eq!(held.committed(&key, &Committed::Granted), Some("window A"));
    assert_eq!(held.committed(&key, &Committed::Granted), None, "once");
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
    assert!(!held.declines(&AttemptKey::decline(&card, Some(M)).unwrap(), &card));
    assert_eq!(held.chose(&key, true), Some("window A"));
    assert!(held.choose(&key, &drawn, now).is_none());
    assert!(!held.free(&key, now));
    for machine in [Some(M), None] {
        let decline = AttemptKey::decline(&card, machine).unwrap();
        assert!(!held.declines(&decline, &card), "after the choice");
    }
}

/// A choice the transport proved never left leaves a grant with no choice
/// handed off: never a second commit or choice, but one fresh Decline on
/// the filing that was granted, unchanged, and nothing after it.
#[test]
fn after_an_unsent_choice_only_one_decline_of_the_granted_filing_goes() {
    let _on = allow_for_tests();
    let (mut held, card, drawn) = committing();
    let key = drawn.key();
    let now = at(&card);
    held.committed(&key, &Committed::Granted);
    held.choose(&key, &drawn, now).unwrap();
    assert_eq!(held.chose(&key, false), Some("window A"));
    assert!(held.granted(&key).is_some());
    assert!(!held.free(&key, now));
    let decline = AttemptKey::decline(&card, Some(M)).unwrap();
    let replaced = card_of(&changed(&shell(), |s| {
        s["durations"] = json!(["once"]);
    }));
    assert_eq!(replaced.id, card.id);
    assert!(!held.declines(&decline, &replaced), "not on a replacement");
    assert!(held.decline(&decline, &card));
    assert!(!held.decline(&decline, &card), "one Decline");
    assert!(held.choose(&key, &drawn, now).is_none());
    assert!(!held.free(&key, now));
}

/// A well-formed refusal of the one request ends this Allow: no new Allow,
/// but one Decline. A check the person turned down frees the filing for a
/// new press, once any wait it asked for is over, and Decline meanwhile.
/// A commit that never left frees it at once. Anything else holds it for
/// good, Decline included.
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
    assert!(held.declines(&AttemptKey::decline(&card, None).unwrap(), &card));

    let (held, card, drawn) = decline_after(cancelled(Some(2_500)));
    assert!(!held.free(&drawn.key(), 2_499));
    assert!(held.shows_allow(&drawn.key()), "drawn, refused until then");
    assert!(held.free(&drawn.key(), 2_500));
    assert!(held.declines(&AttemptKey::decline(&card, Some(M)).unwrap(), &card));

    for outcome in [cancelled(None), Committed::NotSent] {
        let (held, card, drawn) = decline_after(outcome.clone());
        assert!(held.free(&drawn.key(), at(&card)), "{outcome:?}");
        assert!(held.declines(&AttemptKey::decline(&card, None).unwrap(), &card));
    }

    let (mut held, card, drawn) = decline_after(Committed::Uncertain);
    assert!(!held.free(&drawn.key(), now + 1_000_000));
    assert!(!held.shows_allow(&drawn.key()));
    for machine in [Some(M), None] {
        let key = AttemptKey::decline(&card, machine).unwrap();
        assert!(!held.decline(&key, &card), "nothing more, Decline included");
    }
    assert!(held.granted(&drawn.key()).is_none());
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
    assert!(held.decline(&unknown, &card));
    assert!(!held.free(&drawn.key(), now), "M arriving later");
    let handoff = drawn.clone().issue(now).unwrap();
    assert!(held.hand_on("window B", handoff, now).is_err());
    assert!(!held.declines(&AttemptKey::decline(&card, Some(M)).unwrap(), &card));
    held.undecline(&unknown);
    assert!(
        held.free(&drawn.key(), now),
        "never handed to the transport"
    );
    let handoff = drawn.clone().issue(now).unwrap();
    assert!(held.hand_on("window B", handoff, now).is_ok());
    assert!(!held.declines(&unknown, &card), "an Allow on its way");
    // Another M's filing of the same card is another key, but a Decline
    // without M still meets it.
    let other = AttemptKey::decline(&card, Some(&"5".repeat(32))).unwrap();
    assert!(held.declines(&other, &card));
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
