//! Approvals' recorded removal of a rule while an email it permitted is
//! still with Apple Mail, replayed through the page from its first list to
//! its last.

use serde_json::{Value, json};

use super::*;
use crate::wire::permissions::{RemovalScope, Scoped};

const WORDS: &str = "The rule is removed. Apple Mail may still finish an email or draft that was \
                     already handed to it.";

fn cases() -> Value {
    let recorded: Value =
        serde_json::from_str(fixture!("permissions-save-unconfirmed-v1/cases.json")).unwrap();
    recorded["cases"].clone()
}

/// A recorded body as it comes on the wire.
fn wrapped(body: &Value) -> Vec<u8> {
    serde_json::to_vec(&json!({ "result": body })).unwrap()
}

/// Reads the recorded list `body` and draws the page over it.
fn list(held: &mut Permissions, body: &Value) -> List {
    held.begin_read();
    let (read, skipped) = permissions::list_outcome(Ok(wrapped(body))).unwrap();
    assert!(skipped.is_empty(), "skipped rows: {skipped:?}");
    held.apply_read(Ok((read, skipped)));
    list_of(held, None)
}

/// The recorded answer to a removal of `grant`, which asks for exactly the
/// recorded request.
fn answered(grant: &Grant, step: &Value) -> Revoke {
    assert_eq!(permissions::revoke_params(grant), step["request"]);
    permissions::revoke_outcome(Ok(wrapped(&step["reply"])))
}

/// Takes in a removal's answer, and asks for the whole list next, as the
/// app does after a pending one.
fn take(held: &mut Permissions, grant: &Grant, outcome: Revoke) -> List {
    held.revoked(grant, outcome, Some("Studio".into()));
    held.read_whole_next();
    list_of(held, None)
}

/// The notice says the holder's words from the answer until the list after
/// the confirmation, through a repeated removal that is still pending. The
/// confirmation itself goes to Approvals: the app learns of it only from
/// that list. A removal after it finds nothing and brings no notice back.
#[test]
fn the_recorded_removal_says_its_words_until_the_row_is_gone() {
    let cases = cases();
    let case = &cases["sequence-local-desktop"];
    let mut held = Permissions::default();
    let page = list(&mut held, &case["inventory_before_revoke"]);
    assert!(page.saved.is_empty());
    let grant = page.given[0].rows[0]
        .revoke
        .as_ref()
        .expect("its Revoke")
        .grant
        .clone();
    assert!(revocable(&held, &grant));

    held.revoked(&grant, Revoke::Sending, None);
    let outcome = answered(&grant, &case["revoke"]);
    assert_eq!(outcome, Revoke::Pending(Some(WORDS.into())));
    let page = take(&mut held, &grant, outcome);
    assert_eq!(page.saved, [WORDS]);

    let page = list(&mut held, &case["inventory_revoke_pending"]);
    assert_eq!(page.saved, [WORDS]);
    let row = &page.given[0].rows[0];
    assert_eq!(row.status.as_deref(), Some("Revoke pending"));
    assert!(row.revoke.is_none());
    let waiting = held.inventory.as_ref().unwrap().grants[0].clone();
    assert!(waiting.revoke_pending && !revocable(&held, &waiting));

    // The page offers no second removal, but another app can repeat it.
    let repeated = answered(&grant, &case["repeated_revoke"]);
    assert_eq!(repeated, Revoke::Pending(Some(WORDS.into())));
    let page = take(&mut held, &grant, repeated);
    assert_eq!(page.saved, [WORDS], "still one notice");
    let page = list(&mut held, &case["inventory_revoke_pending"]);
    assert_eq!(page.saved, [WORDS]);

    assert_eq!(case["confirmation"]["outcome"], "revoked");
    let page = list(&mut held, &case["inventory_after_confirmation"]);
    assert!(page.saved.is_empty(), "{:?}", page.saved);
    assert!(page.given.is_empty() && page.empty.is_some());

    let gone = answered(&grant, &case["last_revoke"]);
    assert_eq!(gone, Revoke::AlreadyGone);
    assert!(take(&mut held, &grant, gone).saved.is_empty());
}

/// Every caller's recorded reply reads the same: a single removal's, and
/// the result of one that names its row as a target.
#[test]
fn each_recorded_caller_gets_the_same_words() {
    let cases = cases();
    for caller in ["local-desktop", "paired-desktop", "phone"] {
        let single = &cases[format!("revoke-{caller}")];
        assert_eq!(
            permissions::revoke_outcome(Ok(wrapped(&single["reply"]))),
            Revoke::Pending(Some(WORDS.into())),
            "{caller}"
        );
        let target = &cases[format!("targets-{caller}")];
        assert_eq!(
            target["request"]["scope"],
            RemovalScope::ThisComputer.wire()
        );
        assert_eq!(
            permissions::scoped_revoke_outcome(Ok(wrapped(&target["reply"])), &target["request"]),
            Scoped::Accepted(Some(WORDS.into())),
            "{caller}"
        );
    }
}

/// Approvals leaves out a holder's message that isn't one line. The removal
/// is still pending, and the notice says the usual sentence.
#[test]
fn a_removal_whose_message_was_dropped_shows_the_usual_notice() {
    let cases = cases();
    let before = &cases["sequence-local-desktop"]["inventory_before_revoke"];
    let mut held = Permissions::default();
    let page = list(&mut held, before);
    let grant = page.given[0].rows[0].revoke.as_ref().unwrap().grant.clone();
    let outcome = answered(&grant, &cases["invalid-message"]);
    assert_eq!(outcome, Revoke::Pending(None));
    assert_eq!(
        take(&mut held, &grant, outcome).saved,
        ["Revoke pending on Studio. Browser and Computer Use applies it as soon as it can."]
    );
}

/// Browser and Computer Use keeps a removed rule in its own list until the
/// rule's email is done. Approvals lists that row with the removal it has
/// saved, so the notice stands as long as the holder lists the row, and
/// goes with it.
#[test]
fn the_holders_recorded_lists_keep_the_notice_until_the_email_is_done() {
    let recording = fixture!("apple-mail-withdrawals-1222b-pretag/rule-removal-list.json");
    let lists: Vec<Value> = serde_json::from_str(recording).unwrap();
    let [waiting, done] = &lists[..] else {
        panic!("two recorded lists")
    };
    let saved = cases()["sequence-local-desktop"]["inventory_revoke_pending"]["modules"][0]
        ["grants"][0]["revoke_pending"]
        .clone();
    assert!(saved["requested_at_ms"].is_i64());
    // The holder's list as Approvals passes it on.
    let passed_on = |version: &str, holders: &Value, removal: Option<&Value>| {
        let mut grants = holders["response"]["grants"].clone();
        if let Some(removal) = removal {
            grants[0]["revoke_pending"] = removal.clone();
        }
        json!({
            "modules": [{"grants": grants, "module": "cerebellum", "status": "ok"}],
            "version": version,
        })
    };
    let mut held = Permissions::default();
    let page = list(&mut held, &passed_on("before", waiting, None));
    let grant = page.given[0].rows[0].revoke.as_ref().unwrap().grant.clone();
    let pending = Revoke::Pending(Some(WORDS.into()));
    assert_eq!(take(&mut held, &grant, pending).saved, [WORDS]);
    let page = list(&mut held, &passed_on("waiting", waiting, Some(&saved)));
    assert_eq!(page.saved, [WORDS]);
    let status = page.given[0].rows[0].status.as_deref();
    assert_eq!(status, Some("Revoke pending"));
    let page = list(&mut held, &passed_on("done", done, None));
    assert!(page.saved.is_empty() && page.given.is_empty());
}
