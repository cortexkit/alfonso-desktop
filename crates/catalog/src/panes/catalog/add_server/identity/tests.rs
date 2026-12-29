use super::*;
use crate::panes::connections::tools::shared::Shared;
use crate::wire::connections::{Connection, Origin};

const URL: &str = "https://Docs.Example.test:443/MCP?team=dev";
const ID: &str = "plugin-added__teamdocs";

fn row(id: &str, url: &str, state: Health) -> Connection {
    Connection {
        connection_id: id.into(),
        name: Some("Team docs".into()),
        account: None,
        credential: None,
        plugin: None,
        url: Some(url.into()),
        origin: Some(Origin::Added),
        kind: None,
        server_digest: None,
        server: None,
        command: None,
        args: Vec::new(),
        enabled_for: None,
        tools: None,
        start_error: None,
        purpose: None,
        env_var: None,
        missing_scopes: Vec::new(),
        missing_access: Vec::new(),
        ask_for_access: None,
        needs_access: None,
        change: None,
        problem: None,
        state,
    }
}

fn overview(rows: Vec<Connection>) -> Overview {
    Overview {
        connections_complete: true,
        digest: "digest".into(),
        connections: rows,
        not_added: Vec::new(),
        bots: Vec::new(),
        search: Vec::new(),
    }
}

fn listed(state: Health) -> Overview {
    overview(vec![row(ID, URL, state)])
}

fn identity() -> Identity {
    Identity::new(ID.into(), URL.into())
}

/// Nothing counts before a read sent after the add: absence is "not listed
/// yet", and a listing from an earlier read is no proof.
#[test]
fn only_a_read_sent_after_the_add_establishes_the_server() {
    let mut clock = Shared::default();
    let before = clock.overview_sent();
    let mut identity = identity();
    assert!(!identity.overview_answered(before, Some(&listed(Health::AuthRequired))));
    assert_eq!(identity.shows(), Shows::Waiting);
    let after = clock.overview_sent();
    identity.overview_sent(after);
    assert!(!identity.overview_answered(before, Some(&listed(Health::AuthRequired))));
    assert_eq!(identity.shows(), Shows::Waiting, "a stale listing");
    // Not listed yet: still waiting, not lost.
    identity.overview_answered(after, Some(&overview(Vec::new())));
    assert_eq!(identity.shows(), Shows::Waiting);
    assert!(!identity.established());
    let next = clock.overview_sent();
    assert!(identity.overview_answered(next, Some(&listed(Health::AuthRequired))));
    assert_eq!(identity.shows(), Shows::SignIn);
    assert!(identity.may_sign_in());
    assert!(identity.established());
}

/// Answers arriving out of order: one to an older read than one already
/// judged is passed over, whichever way it points.
#[test]
fn an_older_answer_never_turns_the_page_back() {
    let mut clock = Shared::default();
    let mut identity = identity();
    let first = clock.overview_sent();
    identity.overview_sent(first);
    let second = clock.overview_sent();
    identity.overview_answered(second, Some(&listed(Health::AuthRequired)));
    assert_eq!(identity.shows(), Shows::SignIn);
    assert!(!identity.overview_answered(first, Some(&overview(Vec::new()))));
    assert_eq!(identity.shows(), Shows::SignIn, "a stale absence");

    let mut identity = self::identity();
    let first = clock.overview_sent();
    identity.overview_sent(first);
    let second = clock.overview_sent();
    let third = clock.overview_sent();
    identity.overview_answered(second, Some(&listed(Health::AuthRequired)));
    identity.overview_answered(third, Some(&overview(Vec::new())));
    assert_eq!(identity.shows(), Shows::Gone);
    identity.overview_answered(second, Some(&listed(Health::AuthRequired)));
    assert_eq!(identity.shows(), Shows::Gone, "a stale listing");
}

/// Once listed, a read without the server, or with another server at the
/// address, ends it for good, even when the same values come back.
#[test]
fn a_removal_or_replacement_ends_the_opening_for_good() {
    let mut clock = Shared::default();
    for after in [
        overview(Vec::new()),
        overview(vec![row(
            "plugin-added__teamdocs9",
            URL,
            Health::AuthRequired,
        )]),
        // The same id, no longer added at this address.
        overview(vec![row(
            ID,
            "https://Docs.Example.test:443/mcp?team=dev",
            Health::AuthRequired,
        )]),
        overview(vec![Connection {
            origin: None,
            kind: None,
            server_digest: None,
            server: None,
            command: None,
            args: Vec::new(),
            enabled_for: None,
            ..row(ID, URL, Health::AuthRequired)
        }]),
    ] {
        let mut identity = identity();
        let sent = clock.overview_sent();
        identity.overview_sent(sent);
        identity.overview_answered(sent, Some(&listed(Health::AuthRequired)));
        assert!(identity.may_sign_in());
        identity.overview_answered(clock.overview_sent(), Some(&after));
        assert_eq!(identity.shows(), Shows::Gone, "{after:?}");
        identity.overview_answered(clock.overview_sent(), Some(&listed(Health::AuthRequired)));
        assert_eq!(identity.shows(), Shows::Gone, "back with the same values");
        assert!(!identity.check_again());
    }
    // Another server at the address before this one was ever listed: it
    // was replaced already.
    let mut identity = identity();
    let sent = clock.overview_sent();
    identity.overview_sent(sent);
    identity.overview_answered(
        sent,
        Some(&overview(vec![
            row(ID, URL, Health::AuthRequired),
            row("plugin-added__teamdocs9", URL, Health::AuthRequired),
        ])),
    );
    assert_eq!(identity.shows(), Shows::Gone);
}

/// A sign-in kept for the address may make the server active at once:
/// its state shows, and no Sign in is offered. Two rows with the id tell
/// nothing.
#[test]
fn a_server_in_another_state_shows_its_state_and_offers_no_sign_in() {
    let mut clock = Shared::default();
    for state in [Health::Pending, Health::Active, Health::Degraded] {
        let mut identity = identity();
        let sent = clock.overview_sent();
        identity.overview_sent(sent);
        identity.overview_answered(sent, Some(&listed(state)));
        assert_eq!(identity.shows(), Shows::Status(state));
        assert!(!identity.may_sign_in());
    }
    let mut identity = identity();
    let sent = clock.overview_sent();
    identity.overview_sent(sent);
    identity.overview_answered(
        sent,
        Some(&overview(vec![
            row(ID, URL, Health::AuthRequired),
            Connection {
                origin: None,
                kind: None,
                server_digest: None,
                server: None,
                command: None,
                args: Vec::new(),
                enabled_for: None,
                ..row(ID, "https://elsewhere.test/mcp", Health::Active)
            },
        ])),
    );
    assert_eq!(identity.shows(), Shows::Unclear);
    assert!(!identity.may_sign_in());
}

/// A failed read keeps Sign in… waiting, with one Check again at a time.
#[test]
fn a_failed_read_waits_for_check_again() {
    let mut clock = Shared::default();
    let mut identity = identity();
    assert!(!identity.check_again(), "nothing failed");
    let sent = clock.overview_sent();
    identity.overview_sent(sent);
    identity.overview_answered(sent, None);
    assert_eq!(identity.shows(), Shows::Unchecked { checking: false });
    assert!(!identity.may_sign_in());
    assert!(identity.check_again());
    assert!(!identity.check_again(), "one at a time");
    assert_eq!(identity.shows(), Shows::Unchecked { checking: true });
    let again = clock.overview_sent();
    identity.checked_sent(again);
    identity.overview_answered(again, Some(&listed(Health::AuthRequired)));
    assert!(identity.may_sign_in());
    // A later failure after it was listed holds Sign in… back again.
    identity.overview_answered(clock.overview_sent(), None);
    assert!(!identity.may_sign_in());
    assert!(identity.established());
}

/// A read Check again sent stays current until it or a later read is
/// judged: an older read failing late leaves it out and Check again held
/// back, while a newer one failing frees Check again, and the late answer
/// to the read it replaced counts for nothing.
#[test]
fn check_again_waits_only_while_its_read_is_current() {
    let mut clock = Shared::default();
    let mut identity = identity();
    let first = clock.overview_sent();
    identity.overview_sent(first);
    let older = clock.overview_sent();
    identity.overview_answered(first, None);
    assert!(identity.check_again());
    let check = clock.overview_sent();
    identity.checked_sent(check);
    // A read sent before the check fails late: the check is still out.
    identity.overview_answered(older, None);
    assert_eq!(identity.shows(), Shows::Unchecked { checking: true });
    assert!(!identity.check_again(), "its read is current");
    // A read sent after the check fails: nothing current remains.
    let newer = clock.overview_sent();
    identity.overview_answered(newer, None);
    assert_eq!(identity.shows(), Shows::Unchecked { checking: false });
    // The check's own answer, behind the newer one judged, counts for
    // nothing, even listing the server.
    assert!(!identity.overview_answered(check, Some(&listed(Health::AuthRequired))));
    assert!(!identity.may_sign_in());
    // One more Check again goes, and its fresh answer works.
    assert!(identity.check_again());
    let fresh = clock.overview_sent();
    identity.checked_sent(fresh);
    identity.overview_answered(fresh, Some(&listed(Health::AuthRequired)));
    assert!(identity.may_sign_in());

    // A Check again that couldn't be sent frees the button again.
    let mut identity = self::identity();
    let sent = clock.overview_sent();
    identity.overview_sent(sent);
    identity.overview_answered(sent, None);
    assert!(identity.check_again());
    identity.checked_unsent();
    assert_eq!(identity.shows(), Shows::Unchecked { checking: false });
    assert!(identity.check_again());
}

/// After a change of the daemon link, neither a late answer to a read sent
/// before it nor a fresh read listing identical values can offer Sign in,
/// whether or not the server was listed before the change; a Check again
/// that was out is no longer shown as out.
#[test]
fn a_link_change_ends_sign_in_whether_or_not_the_server_was_listed() {
    let mut clock = Shared::default();
    for established in [false, true] {
        let mut identity = identity();
        let sent = clock.overview_sent();
        identity.overview_sent(sent);
        if established {
            identity.overview_answered(sent, Some(&listed(Health::AuthRequired)));
            assert!(identity.may_sign_in(), "a held press would see this");
        }
        let late = clock.overview_sent();
        identity.link_changed();
        assert_eq!(identity.shows(), Shows::Unconfirmed, "{established}");
        assert!(!identity.may_sign_in(), "{established}: a held press");
        assert!(!identity.overview_answered(late, Some(&listed(Health::AuthRequired))));
        let fresh = clock.overview_sent();
        assert!(!identity.overview_answered(fresh, Some(&listed(Health::AuthRequired))));
        assert_eq!(identity.shows(), Shows::Unconfirmed, "{established}");
        assert!(!identity.check_again(), "{established}");
        assert_eq!(identity.established(), established);
    }
    // A Check again out at the change isn't left showing as out.
    let mut identity = identity();
    let sent = clock.overview_sent();
    identity.overview_sent(sent);
    identity.overview_answered(sent, None);
    assert!(identity.check_again());
    identity.checked_sent(clock.overview_sent());
    identity.link_changed();
    assert_eq!(identity.shows(), Shows::Unconfirmed);
    // An opening already over stays as it was.
    let mut identity = self::identity();
    let sent = clock.overview_sent();
    identity.overview_sent(sent);
    identity.overview_answered(sent, Some(&listed(Health::AuthRequired)));
    identity.overview_answered(clock.overview_sent(), Some(&overview(Vec::new())));
    identity.link_changed();
    assert_eq!(identity.shows(), Shows::Gone);
}

/// Without a link change, a later read listing the same server leaves
/// Sign in… offered.
#[test]
fn an_uninterrupted_opening_keeps_offering_sign_in() {
    let mut clock = Shared::default();
    let mut identity = identity();
    let sent = clock.overview_sent();
    identity.overview_sent(sent);
    identity.overview_answered(sent, Some(&listed(Health::AuthRequired)));
    for _ in 0..3 {
        identity.overview_answered(clock.overview_sent(), Some(&listed(Health::AuthRequired)));
        assert!(identity.may_sign_in());
    }
}
