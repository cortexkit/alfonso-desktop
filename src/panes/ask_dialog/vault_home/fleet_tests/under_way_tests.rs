//! A fleet card's Allow when the app closes between the vault's commit and
//! the choice: what a second app over the same folder offers, and sends.

use alfonso_core::wire::Op;
use alfonso_core::wire::vault_answer::Stopped;

use super::commit_tests::{AGAIN, ANSWER_AGAIN, V4_REQUEST, granted, holds, recording};
use super::*;
use crate::approvals_under_way::folder::Folder;

/// The card open in an app that keeps its approvals in `folder`. The vault
/// says nothing about its home, which going on doesn't need.
fn started(folder: &Folder, card: &Card, home: Option<Vec<u8>>) -> Fleet {
    let starts = folder.starts();
    Fleet::open(card, home, move |s| {
        trusted(s);
        starts(s);
    })
}

#[test]
fn an_allow_under_way_goes_on_after_a_start_with_one_press() {
    let _on = fleet_secret_card::allow_for_tests();
    let card = card_of(&served(V4));
    for after_the_yes in [false, true] {
        let folder = Folder::new(&format!("fleet-{after_the_yes}"));
        let mut first = started(&folder, &card, Some(fleet_home(F)));
        first.press("1");
        assert_eq!(folder.stage().as_deref(), Some("asked"));
        let commit = first.calls(Op::VaultSecretApprove);
        if after_the_yes {
            first.answer(Ok(granted(V4_REQUEST)));
            assert_eq!(first.choices().len(), 1, "the answer is on its way");
            assert_eq!(folder.stage().as_deref(), Some("granted"));
        }
        drop(first);

        let mut w = started(&folder, &card, None);
        assert!(!w.allow_drawn() && !w.decline_drawn(), "{after_the_yes}");
        w.sends_nothing_more("before the press");
        assert_eq!(w.vault_calls.get(), 0, "nothing by itself");
        if !after_the_yes {
            assert_eq!(w.goes_on_with().as_deref(), AGAIN);
            assert!(w.reads(&Stopped::Unconfirmed.message()));
            w.go_on();
            assert_eq!(w.calls(Op::VaultSecretApprove), commit, "the same bytes");
            w.answer(Ok(granted(V4_REQUEST)));
            assert!(w.choices().is_empty(), "this window never showed a review");
        }
        assert_eq!(w.goes_on_with().as_deref(), ANSWER_AGAIN);
        assert_eq!(folder.stage().as_deref(), Some("granted"));
        if after_the_yes {
            assert!(w.reads(&holds("The answer could not be confirmed.")));
        }
        w.go_on();
        let choices = w.choices();
        assert_eq!(choices.len(), 1);
        assert_eq!(
            choices[0]["params"],
            recording("local-desktop-v4-allow.json")["params"]
        );
        w.answer(Ok(recording("local-desktop-v4-allow.json")["reply"].clone()));
        assert!(w.rt.state.windows.first().dialog.is_none());
        assert_eq!(folder.stage(), None, "the answer arrived");
        assert!(w.sent().is_empty(), "never a Decline");
    }
}

/// A card filed anew under the same id has its own Allow and Decline. The
/// entry waits for its own card, and goes a day after that card's deadline.
#[test]
fn a_changed_card_is_a_new_one_and_the_entry_waits_for_its_time() {
    let _on = fleet_secret_card::allow_for_tests();
    let record = served(V4);
    let card = card_of(&record);
    let folder = Folder::new("fleet-changed");
    let mut first = started(&folder, &card, Some(fleet_home(F)));
    first.press("1");
    drop(first);
    let mut restated = record.clone();
    restated["noAnswer"] = json!("If nobody answers, the key stays unused.");
    let restated = card_of(&restated);
    let mut w = started(&folder, &restated, Some(fleet_home(F)));
    assert!(w.allow_drawn() && w.decline_drawn() && w.goes_on_with().is_none());
    assert_eq!(folder.stage().as_deref(), Some("asked"));
    let day = alfonso_core::approvals_under_way::AFTER_DEADLINE_MS;
    let until = card.expires_at.unwrap() + day;
    for (at, kept) in [(until - 1, 1), (until, 0)] {
        w.set_clock(at);
        let relisted = restated.clone();
        w.update(move |s| {
            listed_here(s, Update::All(vec![]));
            listed_here(s, Update::All(vec![relisted]));
        });
        assert_eq!(folder.entries().len(), kept);
    }
}
