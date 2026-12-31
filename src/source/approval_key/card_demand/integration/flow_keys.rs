//! An automation install's key uses on its approval dialog, checked against
//! the real route that holds the card: this computer's own connection, or a
//! paired computer's link. Each identifier the uses name comes from its own
//! source on that route. The recordings use distinct values so a swapped
//! fingerprint and machine ID cannot pass the check.

use super::grant_answers::served::{apply_list, list_of};
use super::*;
use crate::screen_tests::{rect_of, top_of};

/// Connected Devices identifies the filing computer by this fingerprint.
pub(super) const FILER: &str = "0000000000000000000000000000000a";
pub(super) const MACHINE: &str = "0000000000000000000000000000000b";
pub(super) const ELSE: &str = "0000000000000000000000000000000c";
/// The id the recordings file their card under.
pub(super) const CARD: &str = "el_1";
/// Reads one card. The dialog of a card with several things to sign asks for
/// this once it opens, to learn whether its computer still takes one signature
/// for all of them.
pub(super) const GET: &str = "consent.get";
/// Where the dialog draws the uses.
pub(super) const KEY_ACCESS: &str = "approval-key-access";
/// A connection's statement names only the fingerprint.
pub(super) const CONNECT: &str =
    include_str!("../../../../../fixtures/flow-install-grants-v1.6/fleet-connect-only.json");
/// A saved key's grant names only the machine ID.
pub(super) const DECLARED: &str =
    include_str!("../../../../../fixtures/flow-install-grants-v1.6/vault-declared.json");
/// Both, from the same computer.
pub(super) const MIXED: &str = include_str!(
    "../../../../../fixtures/flow-install-grants-v1.6/fleet-mixed-flow-and-connection-batch.json"
);

/// One recorded card as `route` serves it.
pub(super) fn recorded(sample: &str, route: &str) -> Value {
    let mut book: Value = serde_json::from_str(sample).unwrap();
    book["routes"][route]["get"]["reply"]["result"].take()
}

/// Lists `record` as read from `origin`, a second after it was filed there.
pub(super) fn deliver(w: &mut Window, origin: Option<&str>, record: &Value) {
    let filed = record["createdAtMs"].as_i64().unwrap();
    w.rt.update(|s, _| {
        s.test_clock.as_ref().unwrap().set(filed + 1_000);
        apply_list(s, origin, &list_of(record));
    });
}

pub(super) fn listed(w: &Window) -> bool {
    rect_of(&w.rt, KEY_ACCESS).is_some()
}

fn shows(w: &Window, words: &str) -> bool {
    top_of(&w.rt, words).is_some()
}

/// Lets the window settle, then says whether the uses are listed.
pub(super) fn settles_listed(w: &mut Window) -> bool {
    for _ in 0..4 {
        w.rt.frame(0.);
    }
    listed(w)
}

/// The descriptions of a provider this computer's vault was asked for since
/// the last call.
pub(super) fn describes(w: &mut Window) -> usize {
    let mut sent = 0;
    w.rt.update(|s, _| sent = crate::panes::sign_ins::connect_describes_for_test(s).len());
    sent
}

/// Whether any words drawn begin with `start`.
pub(super) fn says_any(w: &Window, start: &str) -> bool {
    w.rt.elements().iter().any(|e| {
        !e.exiting
            && e.text
                .as_deref()
                .is_some_and(|text| text.starts_with(start))
    })
}

/// Whatever is listed, nothing offers to connect it.
#[track_caller]
pub(super) fn offers_no_connecting(w: &Window) {
    assert!(rect_of(&w.rt, "connect-section").is_none());
    assert!(rect_of(&w.rt, "connect-hint").is_none());
    assert!(!shows(w, alfonso_core::connect::ADD_KEY));
    assert!(!shows(w, &alfonso_core::connect::CAPTION.to_uppercase()));
}

/// This computer as the connection callback reports it at the daemon's
/// epoch, its Connected Devices inventory naming it `fingerprint`.
pub(super) fn here(w: &mut Window, daemon: &StatusService, fingerprint: &'static str) -> u64 {
    w.rt.update(|s, _| {
        install_local(s, daemon);
        s.data.computers.inventory.as_mut().unwrap().fingerprint = Some(fingerprint.into());
    });
    let epoch = daemon.consumer.current_epoch();
    w.rt.update(|s, _| report(s, epoch));
    w.until("this computer’s route", |s| {
        keys(s)
            .here_target
            .as_ref()
            .is_some_and(|target| target.epoch == epoch && target.computer == fingerprint)
    });
    epoch
}

/// The daemon's own description of itself, given to the connection at `epoch`.
pub(super) fn described(w: &mut Window, epoch: u64, machine: &'static str) {
    w.rt.update(|s, _| {
        s.data
            .approval_keys
            .shared_description(Some((epoch, machine.into())))
    });
}

pub(super) fn show_here(w: &mut Window, card: Value) {
    w.close();
    w.rt.update(|s, _| {
        // Nothing that was shown before asked this computer's vault about
        // a provider.
        assert!(crate::panes::sign_ins::connect_describes_for_test(s).is_empty());
    });
    deliver(w, None, &card);
    w.open(CARD);
}

#[test]
fn this_computers_card_lists_its_uses_against_its_own_connection() {
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let daemon = local_daemon(&runtime, &w.approval);
    let epoch = here(&mut w, &daemon, FILER);
    described(&mut w, epoch, ELSE);

    // A connection's statement needs this computer's fingerprint alone.
    show_here(&mut w, recorded(CONNECT, "local-desktop"));
    assert!(settles_listed(&mut w));
    for words in [
        "Version 7 \u{b7} install-A",
        alfonso_core::panes::ask_dialog::approval::flow_keys::COVERS_ALL,
        "KEY ACCESS FOR THIS VERSION",
        "anthropic",
        "Connection",
        "Used on api.anthropic.com, under /v1",
        "Only GET requests",
        "Key goes in the x-api-key header",
        "Decline",
    ] {
        assert!(shows(&w, words), "{words}");
    }
    assert!(rect_of(&w.rt, "vault-item-0").is_some());
    assert!(rect_of(&w.rt, "approval-unreadable").is_none());
    offers_no_connecting(&w);
    // A matching fingerprint cannot vouch for a mismatched machine ID.
    show_here(&mut w, recorded(DECLARED, "local-desktop"));
    assert!(!settles_listed(&mut w));
    assert!(rect_of(&w.rt, "approval-unreadable").is_some());
    described(&mut w, epoch, MACHINE);
    assert!(
        settles_listed(&mut w),
        "the daemon's description vouches for it"
    );
    assert!(shows(&w, "apikey:openai") && shows(&w, "Saved key"));
    offers_no_connecting(&w);
    show_here(&mut w, recorded(MIXED, "local-desktop"));
    assert!(settles_listed(&mut w));
    assert!(rect_of(&w.rt, "vault-item-1").is_some());
    offers_no_connecting(&w);

    // The fingerprint never stands in for the machine ID, nor the other way.
    w.rt.update(|s, _| {
        s.data.computers.inventory.as_mut().unwrap().fingerprint = Some(ELSE.into())
    });
    w.until("the inventory’s new name", |s| {
        keys(s)
            .here_target
            .as_ref()
            .is_some_and(|target| target.computer == ELSE)
    });
    assert!(!settles_listed(&mut w), "the statement's computer is gone");
    show_here(&mut w, recorded(DECLARED, "local-desktop"));
    assert!(
        settles_listed(&mut w),
        "the grant needs only the machine ID"
    );
    show_here(&mut w, recorded(CONNECT, "local-desktop"));
    assert!(
        !settles_listed(&mut w),
        "the machine ID can't vouch for a fingerprint"
    );
    assert_eq!(describes(&mut w), 0);
    // Over this computer's connection, nothing but the registration status
    // reads the window always makes went out: no write and no declaration.
    let operations = daemon.operations();
    assert!(
        operations.iter().all(|op| matches!(
            op.as_str(),
            LOCAL | GET | "route.open" | "server.describe" | DEVICES | COMPUTERS
        )),
        "{operations:?}"
    );
}

#[test]
fn a_description_or_connection_from_before_vouches_for_nothing() {
    let runtime = daemon_runtime();
    let mut w = Window::new();
    let daemon = local_daemon(&runtime, &w.approval);
    let epoch = here(&mut w, &daemon, FILER);
    // A description given to another connection says nothing of this one.
    described(&mut w, epoch + 1, MACHINE);
    show_here(&mut w, recorded(DECLARED, "local-desktop"));
    assert!(!settles_listed(&mut w));
    described(&mut w, epoch, MACHINE);
    assert!(settles_listed(&mut w));
    // The connection drops: what it observed vouches for nothing.
    w.rt.update(|s, _| connection_changed(&mut s.data, ConnectionState::Dropped));
    assert!(!settles_listed(&mut w));
    assert!(rect_of(&w.rt, "approval-unreadable").is_some());
    // The same connection reported again lists the uses again, from its own
    // observations.
    w.rt.update(|s, _| report(s, epoch));
    w.until("the route again", |s| keys(s).here_target.is_some());
    described(&mut w, epoch, MACHINE);
    assert!(settles_listed(&mut w));
}

/// The paired computer `fingerprint`, reached over a link and paired, whose
/// account entries are `entries`.
pub(super) fn paired_with(
    w: &mut Window,
    fingerprint: &'static str,
    entries: &[(&'static str, &'static str)],
) -> Arc<Recorder> {
    let link = paired(&w.approval);
    let entries = entries.to_vec();
    let made = link.link();
    w.rt.update(move |s, _| {
        s.data
            .links
            .stand_in(&entries, [(fingerprint.to_owned(), Some(made))])
    });
    w.until("the paired computer’s status", |s| {
        settled(s, fingerprint) && keys(s).registration.pairing_identity(fingerprint).is_some()
    });
    link
}

pub(super) fn show_there(w: &mut Window, computer: &str, card: Value) {
    w.close();
    w.rt.update(|s, _| {
        assert!(crate::panes::sign_ins::connect_describes_for_test(s).is_empty());
    });
    deliver(w, Some(computer), &card);
    w.open(CARD);
}

/// What the link to a paired computer was asked: only reads and watches,
/// and never this computer's vault's description of a provider.
#[track_caller]
pub(super) fn reads_only(link: &Recorder) {
    for call in link.asked() {
        assert!(!call.write, "{} was sent", call.method);
        assert_ne!(call.method, "connect.describe");
    }
}

#[test]
fn a_paired_computers_card_lists_its_uses_against_that_computers_route() {
    let mut w = Window::new();
    let link = paired_with(&mut w, FILER, &[(FILER, MACHINE)]);
    for (sample, uses) in [(CONNECT, 1), (DECLARED, 1), (MIXED, 2)] {
        show_there(&mut w, FILER, recorded(sample, "paired-desktop"));
        assert!(settles_listed(&mut w));
        assert!(rect_of(&w.rt, &format!("vault-item-{}", uses - 1)).is_some());
        assert!(rect_of(&w.rt, &format!("vault-item-{uses}")).is_none());
        // No key on the paired computer is known missing: nothing says to
        // add one, and nothing here connects it.
        assert!(!says_any(&w, "Add the "));
        offers_no_connecting(&w);
    }
    reads_only(&link);
    assert_eq!(describes(&mut w), 0);
}

#[test]
fn a_paired_computers_two_identifiers_come_from_their_own_sources() {
    // The account's entry for the computer names another daemon.
    let mut w = Window::new();
    let link = paired_with(&mut w, FILER, &[(FILER, ELSE)]);
    show_there(&mut w, FILER, recorded(CONNECT, "paired-desktop"));
    assert!(
        settles_listed(&mut w),
        "a statement needs the fingerprint alone"
    );
    show_there(&mut w, FILER, recorded(DECLARED, "paired-desktop"));
    assert!(
        !settles_listed(&mut w),
        "the fingerprint can't vouch for a machine ID"
    );
    show_there(&mut w, FILER, recorded(MIXED, "paired-desktop"));
    assert!(!settles_listed(&mut w));
    reads_only(&link);

    // Another computer, whose daemon has the card's machine ID as its box id.
    let mut w = Window::new();
    let link = paired_with(&mut w, ELSE, &[(ELSE, MACHINE)]);
    show_there(&mut w, ELSE, recorded(DECLARED, "paired-desktop"));
    assert!(settles_listed(&mut w), "a grant needs the machine ID alone");
    show_there(&mut w, ELSE, recorded(CONNECT, "paired-desktop"));
    assert!(
        !settles_listed(&mut w),
        "the machine ID can't vouch for a fingerprint"
    );
    reads_only(&link);

    // Two entries for the one fingerprint leave its daemon uncertain, and so
    // does another computer's entry with the same box id.
    for entries in [
        &[(FILER, MACHINE), (FILER, ELSE)][..],
        &[(FILER, MACHINE), (ELSE, MACHINE)][..],
    ] {
        let mut w = Window::new();
        paired_with(&mut w, FILER, entries);
        show_there(&mut w, FILER, recorded(DECLARED, "paired-desktop"));
        assert!(!settles_listed(&mut w), "{entries:?}");
        show_there(&mut w, FILER, recorded(CONNECT, "paired-desktop"));
        assert!(settles_listed(&mut w), "{entries:?}");
    }
}

#[test]
fn a_lost_link_or_a_new_delivery_retires_the_listing() {
    let mut w = Window::new();
    paired_with(&mut w, FILER, &[(FILER, MACHINE)]);
    let card = recorded(MIXED, "paired-desktop");
    show_there(&mut w, FILER, card.clone());
    assert!(settles_listed(&mut w));
    // The same card delivered again is listed again, checked against the
    // route as it is now.
    deliver(&mut w, Some(FILER), &card);
    assert!(settles_listed(&mut w));
    // A failed reread of the computer's list retires what the card's
    // entries said: the card stays, but its uses are no longer listed.
    w.rt.update(|s, _| {
        s.data
            .approvals
            .apply_there(FILER, Update::Failed("The list couldn’t be read.".into()));
    });
    assert!(!settles_listed(&mut w));
    assert!(rect_of(&w.rt, "approval-unreadable").is_some());
    deliver(&mut w, Some(FILER), &card);
    assert!(settles_listed(&mut w));
    // A revision under the same id that the check didn't read lists nothing.
    let mut revised = decode(&json!({"result": card}));
    revised.round += 1;
    w.rt.update(move |s, _| display(s, Some(FILER), vec![revised]));
    assert!(!settles_listed(&mut w));
    deliver(&mut w, Some(FILER), &card);
    assert!(settles_listed(&mut w));
    // The link goes: the card stays listed under its computer, but its
    // route vouches for nothing.
    let none: Vec<(String, Option<Arc<dyn PairedLink>>)> = Vec::new();
    w.rt.update(move |s, _| s.data.links.stand_in(&[(FILER, MACHINE)], none));
    assert!(!settles_listed(&mut w));
    assert!(rect_of(&w.rt, "approval-unreadable").is_some());
}
