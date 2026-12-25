//! Whole presses through the reservations and one opening, with replies
//! simulated, every call counted by stage.

use serde_json::{Value, json};

use super::super::dialog::{Blocked, Method, Notice, Page};
use super::super::identity::Shows;
use super::super::import::{Chosen, Import};
use super::super::receipt::{Saved, Stop};
use super::super::reserve::Held;
use super::world::*;
use crate::gate::Press;
use crate::wire::connections::Health;
use crate::wire::connections::add_mcp::{self, Refusal};

const IMPORTED: &str = "https://docs.example.test/mcp";

/// The recorded paste with a header goes all the way: it fills key mode, the press keeps the key in the vault and then adds the
/// server naming it. The key reaches the create's request and nothing else.
#[test]
fn the_recorded_header_paste_goes_through_review_key_mode_and_add() {
    let sample: Value = serde_json::from_slice(fixture_bytes!(
        "connections-app-v1.17/paste-parse/inline-header.json"
    ))
    .unwrap();
    let key = "synthetic-example-not-a-secret";
    let raw = serde_json::to_string_pretty(&sample["paste"]).unwrap();
    let mut world = World::new();
    let mut import = Import::default();
    let Some(Chosen::Server(server)) = import.paste(zeroize::Zeroizing::new(raw)) else {
        panic!("one server fills the form");
    };
    assert!(import.rows().is_empty());
    assert!(!format!("{import:?} {server:?}").contains(key));
    let seeded = world.dialog.fill(server).expect("its key");
    assert_eq!(seeded.as_str(), key);
    *world.field = seeded.to_string();
    assert_eq!(world.dialog.page(), Page::Form);
    assert_eq!(world.dialog.url(), IMPORTED);
    assert_eq!(world.dialog.name(), "Team docs");
    assert_eq!(world.dialog.method(), Method::Key);
    assert_eq!(world.dialog.header_name(), "X-API-Key");
    assert!(world.dialog.continue_to_review());
    assert_eq!(world.dialog.name(), "Team docs", "the imported name stays");
    let attempt = world.press().unwrap();
    assert!(world.field.is_empty(), "the key left its field");
    assert_eq!(world.calls.creates, 1);
    let create = world.last_sent();
    let key_name = add_mcp::key_name(IMPORTED).unwrap();
    assert_eq!(
        create,
        json!({"method": "apikey.create", "params": {"name": key_name, "key": key}})
    );
    let credential = add_mcp::credential_id(IMPORTED).unwrap();
    world.create_answers(attempt, created(&credential, INCARNATION));
    assert_eq!(world.calls.adds, 1);
    assert_eq!(
        world.last_sent(),
        json!({"method": "connections.add_mcp", "params": {
            "auth": "key",
            "credential_id": credential,
            "header_name": "X-API-Key",
            "name": "Team docs",
            "picks": [],
            "url": IMPORTED,
        }})
    );
    world.add_answers(attempt, added("plugin-added__teamdocs2", "pending"));
    assert_eq!(world.dialog.page(), Page::Done);
    assert_eq!(world.reservations.held(IMPORTED), None);
    assert_eq!(
        world.calls,
        Calls {
            creates: 1,
            adds: 1,
            overviews: 1,
            lists: 0,
            stale: 1,
        }
    );
    // Only the create carried the key.
    let carried: Vec<bool> = world
        .sent
        .iter()
        .map(|sent| String::from_utf8_lossy(sent).contains(key))
        .collect();
    assert_eq!(carried, [true, false]);
    for operation in &world.operations {
        assert!(!format!("{operation:?}").contains(key));
    }
    assert!(!format!("{:?}", world.dialog).contains(key));
    assert!(!format!("{:?}", world.reservations).contains(key));
}

/// A sentinel key typed into the form, through every page and both
/// writes: only the create's request ever holds it.
#[test]
fn a_typed_key_reaches_only_the_create() {
    let mut world = World::new();
    world.key_review();
    let attempt = world.press().unwrap();
    world.create_answers(attempt, created(DOCS_KEY, INCARNATION));
    world.add_answers(attempt, added("plugin-added__teamdocs2", "pending"));
    let carried: Vec<bool> = world
        .sent
        .iter()
        .map(|sent| String::from_utf8_lossy(sent).contains(SENTINEL))
        .collect();
    assert_eq!(carried, [true, false]);
    assert!(
        world
            .operations
            .iter()
            .all(|operation| !format!("{operation:?}").contains(SENTINEL))
    );
    assert!(!format!("{:?}", world.dialog).contains(SENTINEL));
    assert!(!format!("{:?}", world.reservations).contains(SENTINEL));
}

/// Every way a press is held back before it is sent writes nothing.
#[test]
fn a_press_held_back_here_writes_nothing() {
    let cases: Vec<(&str, Change)> = vec![
        ("no name", Box::new(|world| world.dialog.edit_name(""))),
        (
            "a name that disguises text",
            Box::new(|world| world.dialog.edit_name("Team\u{202e}docs")),
        ),
        ("no link", Box::new(|world| world.link = None)),
        (
            "a pick renamed",
            Box::new(|world| {
                world.candidates =
                    super::super::picks::candidates([fact("ada", "Ada L", 1), fact("bo", "Bo", 2)]);
            }),
        ),
        (
            "a pick gone",
            Box::new(|world| {
                world.candidates = super::super::picks::candidates([fact("bo", "Bo", 2)]);
            }),
        ),
        (
            "back on the form",
            Box::new(|world| {
                world.dialog.back();
            }),
        ),
    ];
    for (case, change) in cases {
        let mut world = World::new();
        world.form(DOCS, Method::Browser);
        world.review("Team docs", &["ada"]);
        change(&mut world);
        assert!(world.press().is_err(), "{case}");
        assert_eq!(world.calls, Calls::default(), "{case}");
    }
    // A held key repeating, a double click or the click that raised the
    // window: the gate lets none of them through.
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    assert_eq!(world.press_as(Press::Refused).unwrap_err(), "NotAPress");
    assert_eq!(world.calls, Calls::default());
    // A key form without a key, or with a header that isn't a token.
    let mut world = World::new();
    world.form(DOCS, Method::Key);
    world.key("X-API-Key", "   ");
    assert!(!world.dialog.continue_to_review());
    world.key("Bad Header", SENTINEL);
    assert!(!world.dialog.continue_to_review());
    // An address with a backslash or the Arabic letter mark may be signed
    // in to elsewhere, but not added.
    for url in ["https://a.test\\b.test/mcp", "https://a.test/\u{061c}mcp"] {
        assert!(crate::wire::login::server::admissible(url));
        let mut world = World::new();
        world.form(url, Method::Browser);
        assert!(!world.dialog.continue_to_review(), "{url}");
    }
    assert_eq!(world.calls, Calls::default());
}

/// Every stop at the key's create, and every change to the opening
/// between the create and the add: one create, no add, no read, and the
/// address free at once.
#[test]
fn a_create_that_stops_sends_no_add_and_frees_the_address() {
    let short = &INCARNATION[1..];
    let upper = INCARNATION.to_uppercase();
    let replies = [
        ("lost", lost(), Stop::Lost, Saved::Maybe),
        (
            "unreadable",
            body(json!("not an answer")),
            Stop::Unreadable,
            Saved::Maybe,
        ),
        ("not sent", not_sent(), Stop::NotSent, Saved::Nothing),
        (
            "held back by the app",
            Err(crate::wire::withheld("the vault connection changed")),
            Stop::NotSent,
            Saved::Nothing,
        ),
        (
            "refused on the route",
            refusal("denied", None),
            Stop::NotSent,
            Saved::Nothing,
        ),
        ("exists", exists(), Stop::Exists, Saved::Already),
        (
            "invalid name",
            invalid_name(),
            Stop::Refused,
            Saved::Nothing,
        ),
        (
            "another id",
            created("apikey:mcp-remote:docs.example.test-00000000", INCARNATION),
            Stop::OtherId,
            Saved::NotUsed,
        ),
        (
            "a short incarnation",
            created(DOCS_KEY, short),
            Stop::BadIncarnation,
            Saved::NotUsed,
        ),
        (
            "an uppercase incarnation",
            created(DOCS_KEY, &upper),
            Stop::BadIncarnation,
            Saved::NotUsed,
        ),
        (
            "no incarnation",
            body(json!({"result": {"id": DOCS_KEY}})),
            Stop::Unreadable,
            Saved::Maybe,
        ),
    ];
    for (case, reply, stop, saved) in replies {
        let mut world = World::new();
        world.key_review();
        let attempt = world.press().unwrap();
        assert_eq!(world.reservations.held(DOCS), Some(Held::Waiting), "{case}");
        world.create_answers(attempt, reply);
        assert_eq!(
            world.calls,
            Calls {
                creates: 1,
                ..Calls::default()
            },
            "{case}"
        );
        assert_eq!(world.reservations.held(DOCS), None, "{case}");
        assert_eq!(stop.saved(), saved, "{case}");
        assert_eq!(
            world.dialog.notice(),
            Some(&Notice::Stopped(stop)),
            "{case}"
        );
    }

    // The vault's list the app holds shows the id as another incarnation.
    let mut world = World::new();
    world.held_rows = Some(vec![connector(key_row(DOCS_KEY, OTHER_INCARNATION, "ok"))]);
    world.key_review();
    let attempt = world.press().unwrap();
    world.create_answers(attempt, created(DOCS_KEY, INCARNATION));
    assert_eq!(world.calls.adds, 0);
    assert_eq!(
        world.dialog.notice(),
        Some(&Notice::Stopped(Stop::Conflict))
    );
    assert_eq!(Stop::Conflict.saved(), Saved::NotUsed);
    assert_eq!(world.reservations.held(DOCS), None);

    // Changes between the create and the add.
    let changes: Vec<(&str, Change)> = vec![
        (
            "the name edited",
            Box::new(|world| world.dialog.edit_name("Docs")),
        ),
        (
            "back to the form",
            Box::new(|world| {
                world.dialog.back();
            }),
        ),
        ("the link changed", Box::new(|world| world.link = Some(2))),
        ("the link went", Box::new(|world| world.link = None)),
        (
            "a pick rebound",
            Box::new(|world| {
                world.candidates =
                    super::super::picks::candidates([fact("ada", "Ada", 9), fact("bo", "Bo", 2)]);
            }),
        ),
        (
            "a pick toggled",
            Box::new(|world| {
                let candidates = world.candidates.clone();
                world.dialog.toggle_pick("bo", &candidates);
            }),
        ),
    ];
    for (case, change) in changes {
        let mut world = World::new();
        world.form(DOCS, Method::Key);
        world.key("X-API-Key", SENTINEL);
        world.review("Team docs", &["ada"]);
        let attempt = world.press().unwrap();
        change(&mut world);
        world.create_answers(attempt, created(DOCS_KEY, INCARNATION));
        assert_eq!(
            world.calls,
            Calls {
                creates: 1,
                ..Calls::default()
            },
            "{case}"
        );
        assert_eq!(
            world.dialog.notice(),
            Some(&Notice::Stopped(Stop::Changed)),
            "{case}"
        );
        assert_eq!(world.reservations.held(DOCS), None, "{case}");
    }
    // The opening closed before the vault answered.
    let mut world = World::new();
    world.key_review();
    let attempt = world.press().unwrap();
    world.create_answers_closed(attempt, created(DOCS_KEY, INCARNATION));
    assert_eq!(world.calls.adds, 0);
    assert_eq!(world.reservations.held(DOCS), None);
}

/// A row the held list doesn't have is a new key, not a conflict, and a
/// list not read yet conflicts with nothing.
#[test]
fn a_key_missing_from_the_held_list_is_no_conflict() {
    for held in [None, Some(Vec::new())] {
        let mut world = World::new();
        world.held_rows = held;
        world.key_review();
        let attempt = world.press().unwrap();
        world.create_answers(attempt, created(DOCS_KEY, INCARNATION));
        assert_eq!(world.calls.adds, 1);
    }
    let mut world = World::new();
    world.held_rows = Some(vec![connector(key_row(DOCS_KEY, INCARNATION, "ok"))]);
    world.key_review();
    let attempt = world.press().unwrap();
    world.create_answers(attempt, created(DOCS_KEY, INCARNATION));
    assert_eq!(world.calls.adds, 1, "the same incarnation is no conflict");
}

/// Each definite answer to the add: exactly one add, then nothing else is
/// written, signed in or tried again, and the address is free.
#[test]
fn a_service_outcome_ends_the_press_after_one_add() {
    type Reply = fn() -> Result<Vec<u8>, subc_client_rs::CallError>;
    let outcomes: [(&str, Reply, Refusal); 7] = [
        ("declined", declined, Refusal::Declined),
        (
            "already added",
            || recorded_refusal("duplicate_url"),
            Refusal::AlreadyAdded {
                connection_id: Some("plugin-added__teamdocs".into()),
            },
        ),
        (
            "unknown Fonso",
            || recorded_refusal("unknown_pick"),
            Refusal::UnknownAgent,
        ),
        (
            "no check",
            || recorded_refusal("unavailable"),
            Refusal::ConfirmationUnavailable,
        ),
        (
            "unknown credential",
            || recorded_refusal("unknown_credential"),
            Refusal::InvalidRequest,
        ),
        (
            "reloading",
            || refusal("module_reloading", None),
            Refusal::NotRunning,
        ),
        ("other", || refusal("something_new", None), Refusal::Other),
    ];
    for method in [Method::Browser, Method::Anonymous, Method::Key] {
        for (case, reply, refused) in outcomes.clone() {
            let mut world = World::new();
            world.form(DOCS, method);
            if method == Method::Key {
                world.key("X-API-Key", SENTINEL);
            }
            world.review("Team docs", &[]);
            let attempt = world.press().unwrap();
            if method == Method::Key {
                world.create_answers(attempt, created(DOCS_KEY, INCARNATION));
            }
            world.add_answers(attempt, reply());
            let reuse = method == Method::Key
                && matches!(
                    refused,
                    Refusal::Declined | Refusal::UnknownAgent | Refusal::ConfirmationUnavailable
                );
            assert_eq!(
                world.calls,
                Calls {
                    creates: usize::from(method == Method::Key),
                    adds: 1,
                    overviews: 0,
                    lists: usize::from(reuse),
                    stale: 0,
                },
                "{method:?} {case}"
            );
            assert_eq!(
                world.dialog.notice(),
                Some(&Notice::Refused {
                    refusal: refused.clone(),
                    key_saved: method == Method::Key,
                }),
                "{method:?} {case}"
            );
            assert_eq!(world.reservations.held(DOCS), None, "{method:?} {case}");
            assert_eq!(world.dialog.page(), Page::Review, "{method:?} {case}");
            // A late copy of the same answer changes nothing.
            world.add_answers(attempt, added("plugin-added__teamdocs", "pending"));
            assert_eq!(world.dialog.page(), Page::Review, "{method:?} {case}");
        }
    }
    // Refused before it left: nothing was added, nothing is read.
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.add_answers(attempt, not_sent());
    assert!(matches!(
        world.dialog.notice(),
        Some(Notice::NotSent {
            key_saved: false,
            ..
        })
    ));
    assert_eq!(world.calls.adds, 1);
    assert_eq!(world.calls.overviews, 0);
    assert_eq!(world.reservations.held(DOCS), None);
}

/// A browser add that succeeds opens the sign-in page, reads the overview
/// once and marks every list of what Alfonsos may use out of date, with
/// none, one or two picks alike. A key or no-sign-in add ends saved.
#[test]
fn a_success_reads_the_overview_once_and_marks_access_lists_stale() {
    for picks in [&[][..], &["ada"], &["ada", "bo"]] {
        let mut world = World::new();
        world.form(DOCS, Method::Browser);
        world.review("Team docs", picks);
        let attempt = world.press().unwrap();
        let sent = world.last_sent();
        assert_eq!(sent["params"]["picks"], json!(picks));
        world.add_answers(attempt, added("plugin-added__teamdocs", "auth_required"));
        assert_eq!(world.dialog.page(), Page::SignIn);
        assert_eq!(
            world.calls,
            Calls {
                creates: 0,
                adds: 1,
                overviews: 1,
                lists: 0,
                stale: 1,
            }
        );
    }
    let mut world = World::new();
    world.form("http://[::1]:8080/mcp", Method::Anonymous);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.add_answers(attempt, added("plugin-added__teamdocs3", "pending"));
    assert_eq!(world.dialog.page(), Page::Done);
    assert!(world.dialog.identity().is_none(), "no sign-in to start");
}

/// Sign in… waits for the first overview read after the add to list the
/// server by its id, exact address and origin; a later read without it
/// ends the opening, even when it comes back the same.
#[test]
fn sign_in_waits_for_the_server_to_be_listed_and_ends_when_it_goes() {
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    // A read sent before the add, which happens to list a server here.
    let before = world.clock.overview_sent();
    let attempt = world.press().unwrap();
    world.add_answers(attempt, added("plugin-added__teamdocs", "auth_required"));
    let shows = |world: &World| world.dialog.identity().unwrap().shows();
    let row = || added_row("plugin-added__teamdocs", DOCS, Health::AuthRequired);
    world.overview_answers(before, Some(overview(vec![row()])));
    assert_eq!(
        shows(&world),
        Shows::Waiting,
        "an answer from before the add"
    );
    let first = world.last_read();
    world.overview_answers(first, Some(overview(vec![row()])));
    assert_eq!(shows(&world), Shows::SignIn);
    // The watch's next read finds it gone, then back as it was.
    let later = world.clock.overview_sent();
    world.overview_answers(later, Some(overview(Vec::new())));
    assert_eq!(shows(&world), Shows::Gone);
    let again = world.clock.overview_sent();
    world.overview_answers(again, Some(overview(vec![row()])));
    assert_eq!(shows(&world), Shows::Gone, "a return after removal");
    assert_eq!(world.calls.writes(), 1);
}

/// The read after a browser add fails: Sign in… stays held back, and one
/// Check again reads the overview once more. Nothing is written.
#[test]
fn a_failed_read_after_a_browser_add_waits_for_check_again() {
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.add_answers(attempt, added("plugin-added__teamdocs", "auth_required"));
    world.overview_answers(world.last_read(), None);
    let identity = world.dialog.identity().unwrap();
    assert_eq!(identity.shows(), Shows::Unchecked { checking: false });
    assert!(!identity.may_sign_in());
    assert!(world.dialog.check_overview());
    assert!(!world.dialog.check_overview(), "one at a time");
    let sent = world.clock.overview_sent();
    world.calls.overviews += 1;
    world.dialog.checked_overview_sent(sent);
    world.overview_answers(
        sent,
        Some(overview(vec![added_row(
            "plugin-added__teamdocs",
            DOCS,
            Health::AuthRequired,
        )])),
    );
    assert!(world.dialog.identity().unwrap().may_sign_in());
    assert_eq!(
        world.calls,
        Calls {
            creates: 0,
            adds: 1,
            overviews: 2,
            lists: 0,
            stale: 1,
        }
    );
}

/// An add whose outcome is unknown, at its early end or at the deadline:
/// one overview read, and the first answer to it settles the add, saying
/// only whether a server added at the address is in the list. No sign-in
/// is offered either way.
#[test]
fn an_uncertain_add_is_settled_by_one_read_sent_after_it() {
    type Reply = fn() -> Result<Vec<u8>, subc_client_rs::CallError>;
    let uncertain: [(&str, Reply); 4] = [
        ("lost early", lost),
        ("the deadline", || {
            Err(subc_client_rs::CallError::OutcomeUnknown(Box::new(
                std::io::Error::other("deadline"),
            )))
        }),
        ("unreadable", || body(json!("??"))),
        ("contradicting", || {
            added("plugin-added__teamdocs", "pending")
        }),
    ];
    for (case, reply) in uncertain {
        for listed in [true, false] {
            let mut world = World::new();
            world.form(DOCS, Method::Browser);
            world.review("Team docs", &[]);
            let earlier = world.clock.overview_sent();
            let attempt = world.press().unwrap();
            world.add_answers(attempt, reply());
            assert_eq!(world.dialog.notice(), Some(&Notice::Uncertain), "{case}");
            assert_eq!(world.calls.overviews, 1, "{case}");
            assert_eq!(world.reservations.held(DOCS), Some(Held::Waiting), "{case}");
            let rows = if listed {
                vec![added_row(
                    "plugin-added__teamdocs",
                    DOCS,
                    Health::AuthRequired,
                )]
            } else {
                Vec::new()
            };
            // An answer to a read sent before the add settles nothing.
            world.overview_answers(earlier, Some(overview(rows.clone())));
            assert_eq!(world.reservations.held(DOCS), Some(Held::Waiting), "{case}");
            world.overview_answers(world.last_read(), Some(overview(rows)));
            assert_eq!(world.reservations.held(DOCS), None, "{case}");
            assert_eq!(
                world.dialog.notice(),
                Some(if listed {
                    &Notice::InList
                } else {
                    &Notice::MaybeNotAdded
                }),
                "{case}"
            );
            assert_eq!(world.dialog.page(), Page::Review, "{case}");
            assert_eq!(
                world.calls,
                Calls {
                    creates: 0,
                    adds: 1,
                    overviews: 1,
                    lists: 0,
                    stale: usize::from(listed),
                },
                "{case}"
            );
        }
    }
}

#[test]
fn a_late_overview_does_not_settle_an_uncertain_add_after_a_newer_read_failed() {
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.add_answers(attempt, lost());
    let first = world.last_read();
    let next = world.clock.overview_sent();
    world.overview_answers(next, None);
    world.overview_answers(first, Some(overview(Vec::new())));
    assert_eq!(
        world.reservations.held(DOCS),
        Some(Held::Unknown { checking: false })
    );
    assert!(world.approval().is_err());
    let steps = world.reservations.check_again(DOCS);
    world.run(steps);
    assert_eq!(world.calls.overviews, 2);
    world.overview_answers(
        world.last_read(),
        Some(overview(vec![added_row(
            "plugin-added__teamdocs",
            DOCS,
            Health::Active,
        )])),
    );
    assert_eq!(world.dialog.notice(), Some(&Notice::InList));
    assert_eq!(world.calls.writes(), 1);
}

#[test]
fn a_browser_add_answering_after_reconnect_cannot_reopen_sign_in() {
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.reconnect();
    world.add_answers(attempt, added("plugin-added__teamdocs", "auth_required"));
    world.overview_answers(
        world.last_read(),
        Some(overview(vec![added_row(
            "plugin-added__teamdocs",
            DOCS,
            Health::AuthRequired,
        )])),
    );
    assert_eq!(world.calls.writes(), 1);
    assert!(world.reservations.held(DOCS).is_none());
    assert_eq!(world.dialog.identity().unwrap().shows(), Shows::Unconfirmed);
    assert!(!world.dialog.identity().unwrap().may_sign_in());
}

/// The same browser add with the link unchanged: the first listing after
/// it offers Sign in…, and the address is free.
#[test]
fn a_browser_add_answering_on_the_same_link_offers_sign_in() {
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.add_answers(attempt, added("plugin-added__teamdocs", "auth_required"));
    assert_eq!(world.dialog.page(), Page::SignIn);
    world.overview_answers(
        world.last_read(),
        Some(overview(vec![added_row(
            "plugin-added__teamdocs",
            DOCS,
            Health::AuthRequired,
        )])),
    );
    assert_eq!(world.calls.writes(), 1);
    assert!(world.reservations.held(DOCS).is_none());
    assert_eq!(world.dialog.identity().unwrap().shows(), Shows::SignIn);
    assert!(world.dialog.identity().unwrap().may_sign_in());
}

#[test]
fn an_old_listing_cannot_offer_sign_in_across_reconnect() {
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.add_answers(attempt, added("plugin-added__teamdocs", "auth_required"));
    let old = world.last_read();
    world.dialog.link_changed();
    world.link = Some(2);
    world.overview_answers(
        old,
        Some(overview(vec![added_row(
            "plugin-added__teamdocs",
            DOCS,
            Health::AuthRequired,
        )])),
    );
    assert!(!world.dialog.identity().is_some_and(|id| id.may_sign_in()));
    assert_eq!(world.calls.writes(), 1);
}

/// A failed settling read leaves the add unknown, the address held and Add
/// waiting; only Check again reads, once at a time, and nothing is
/// written.
#[test]
fn an_unknown_add_waits_for_check_again_and_writes_nothing() {
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.add_answers(attempt, lost());
    world.overview_answers(world.last_read(), None);
    assert_eq!(
        world.reservations.held(DOCS),
        Some(Held::Unknown { checking: false })
    );
    assert_eq!(world.approval().unwrap_err(), "Unknown");
    let steps = world.reservations.check_again(DOCS);
    world.run(steps);
    assert_eq!(world.calls.overviews, 2);
    assert_eq!(
        world.reservations.held(DOCS),
        Some(Held::Unknown { checking: true })
    );
    assert!(
        world.reservations.check_again(DOCS).is_empty(),
        "one at a time"
    );
    world.overview_answers(world.last_read(), None);
    assert_eq!(
        world.reservations.held(DOCS),
        Some(Held::Unknown { checking: false })
    );
    let steps = world.reservations.check_again(DOCS);
    world.run(steps);
    world.overview_answers(world.last_read(), Some(overview(Vec::new())));
    assert_eq!(world.reservations.held(DOCS), None);
    assert_eq!(world.dialog.notice(), Some(&Notice::MaybeNotAdded));
    assert_eq!(world.calls.writes(), 1);
    assert_eq!(world.calls.overviews, 3);
}

/// Closed while the add was out; the add is lost, its settling read fails;
/// a new opening on the address shows it unknown, and one Check again
/// settles it without offering a sign-in.
#[test]
fn a_lost_add_after_close_is_settled_from_a_later_opening() {
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.dialog = Default::default();
    world.add_answers(attempt, lost());
    assert_eq!(world.calls.overviews, 1, "read with no window showing it");
    world.overview_answers(world.last_read(), None);
    // Opened again on the same address.
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    assert_eq!(world.approval().unwrap_err(), "Unknown");
    let steps = world.reservations.check_again(DOCS);
    world.run(steps);
    world.overview_answers(
        world.last_read(),
        Some(overview(vec![added_row(
            "plugin-added__teamdocs",
            DOCS,
            Health::AuthRequired,
        )])),
    );
    assert_eq!(world.reservations.held(DOCS), None);
    assert_eq!(world.dialog.notice(), Some(&Notice::InList));
    assert_eq!(world.dialog.page(), Page::Review);
    assert!(world.dialog.identity().is_none(), "no sign-in offered");
    assert_eq!(
        world.calls,
        Calls {
            creates: 0,
            adds: 1,
            overviews: 2,
            lists: 0,
            stale: 1,
        }
    );
}

/// While a press's writes are out, another opening on the address, or the
/// same one pressed again, sends nothing, through the create's handoff to
/// the add; a create that stops frees the address for the other at once.
#[test]
fn a_held_address_waits_in_every_opening_and_is_freed_by_a_stop() {
    let mut world = World::new();
    world.key_review();
    let attempt = world.press().unwrap();
    assert_eq!(world.approval().unwrap_err(), "Pending");
    let mut other = super::super::dialog::Dialog::default();
    other.edit_url(DOCS);
    assert!(other.continue_to_review());
    let held = world.reservations.held(DOCS);
    assert_eq!(
        other.approval(held, &world.candidates, world.link),
        Err(Blocked::Waiting)
    );
    world.create_answers(attempt, created(DOCS_KEY, INCARNATION));
    let held = world.reservations.held(DOCS);
    assert_eq!(
        other.approval(held, &world.candidates, world.link),
        Err(Blocked::Waiting),
        "through the handoff to the add"
    );
    // A second press for the address can't start beside the first.
    let approval = super::super::Approval {
        opening: other.opening(),
        plan: super::super::Plan {
            name: "Team docs".into(),
            url: DOCS.into(),
            way: super::super::Way::Browser,
            picks: Vec::new(),
        },
        operation: crate::gate::Operation {
            kind: "connections.add_mcp",
            target: DOCS.into(),
            choice: String::new(),
        },
    };
    assert_eq!(
        world.reservations.start(&approval, None).unwrap_err(),
        super::super::reserve::Refused::Busy
    );
    assert_eq!(world.calls.writes(), 2);

    // A create that stops frees it for the other opening.
    let mut world = World::new();
    world.key_review();
    let attempt = world.press().unwrap();
    world.create_answers(attempt, exists());
    let held = world.reservations.held(DOCS);
    assert!(other.approval(held, &world.candidates, world.link).is_ok());
}

/// A press the opening moved away from completes as after a close: the
/// key's create hands over to no add, and a success reaches no page, yet
/// the refreshes still happen. The moved opening carries no key.
#[test]
fn a_moved_opening_never_receives_the_old_press() {
    let mut world = World::new();
    world.key_review();
    let attempt = world.press().unwrap();
    world.dialog = world.dialog.moved();
    world.create_answers(attempt, created(DOCS_KEY, INCARNATION));
    assert_eq!(world.calls.adds, 0);
    assert_eq!(world.dialog.notice(), None);
    assert_eq!(world.reservations.held(DOCS), None);
    assert_eq!(world.approval().unwrap_err(), "Key", "no key moved with it");

    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.dialog = world.dialog.moved();
    world.add_answers(attempt, added("plugin-added__teamdocs", "auth_required"));
    assert_eq!(world.dialog.page(), Page::Review);
    assert!(world.dialog.identity().is_none());
    assert_eq!(world.calls.overviews, 1);
    assert_eq!(world.calls.stale, 1);
}

/// An answer for a press already over changes nothing for a newer press.
#[test]
fn a_late_completion_never_touches_a_newer_attempt() {
    let mut world = World::new();
    world.key_review();
    let first = world.press().unwrap();
    world.create_answers(first, exists());
    world.type_key(SENTINEL);
    let second = world.press().unwrap();
    assert_ne!(first, second);
    world.create_answers(first, created(DOCS_KEY, INCARNATION));
    world.add_answers(first, added("plugin-added__teamdocs", "pending"));
    assert_eq!(world.calls.adds, 0);
    assert_eq!(world.reservations.held(DOCS), Some(Held::Waiting));
    world.create_answers(second, created(DOCS_KEY, INCARNATION));
    assert_eq!(world.calls.adds, 1);
    assert_eq!(world.calls.creates, 2);
}

/// Two addresses that differ only in letter case are two servers: holding
/// one leaves the other free.
#[test]
fn addresses_differing_in_case_are_held_apart() {
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    world.press().unwrap();
    let lower = "https://Docs.Example.test:443/mcp?team=dev";
    assert_eq!(world.reservations.held(lower), None);
    assert_eq!(world.reservations.held(DOCS), Some(Held::Waiting));
}

/// A first write that couldn't go at all frees the address at once, with
/// nothing read; a new key's press without a key holds nothing.
#[test]
fn a_write_that_never_went_frees_the_address() {
    use super::super::reserve::Refused;
    for method in [Method::Key, Method::Browser] {
        let mut world = World::new();
        world.form(DOCS, method);
        if method == Method::Key {
            world.key("X-API-Key", SENTINEL);
        }
        world.review("Team docs", &[]);
        let attempt = world.press().unwrap();
        let steps = world.reservations.not_dispatched(attempt, "no link".into());
        world.run(steps);
        assert_eq!(world.reservations.held(DOCS), None, "{method:?}");
        assert_eq!(
            world.dialog.notice(),
            Some(&if method == Method::Key {
                Notice::Stopped(Stop::NotSent)
            } else {
                Notice::NotSent {
                    words: "no link".into(),
                    key_saved: false,
                }
            }),
            "{method:?}"
        );
        assert_eq!(world.calls.overviews, 0, "{method:?}");
        // Its answer, if one came after all, changes nothing.
        world.add_answers(attempt, added("plugin-added__teamdocs", "pending"));
        assert_eq!(world.calls.overviews, 0, "{method:?}");
    }
    let mut world = World::new();
    world.key_review();
    let approval = world.approval().unwrap();
    assert_eq!(
        world.reservations.start(&approval, None).unwrap_err(),
        Refused::Invalid
    );
    assert_eq!(
        world
            .reservations
            .start(
                &approval,
                Some(crate::wire::login::create::KeyText::new(" ".into()))
            )
            .unwrap_err(),
        Refused::Invalid
    );
    assert_eq!(world.reservations.held(DOCS), None);
}

/// The link changes while the read settling an unknown add is out: the
/// add shows unknown with Check again, nothing left showing as being
/// checked, and the old read's late answer settles nothing. Check again on
/// the new link settles it.
#[test]
fn a_reconnect_leaves_an_unknown_add_with_check_again_and_retires_old_reads() {
    for in_list in [true, false] {
        let mut world = World::new();
        world.form(DOCS, Method::Browser);
        world.review("Team docs", &[]);
        let attempt = world.press().unwrap();
        world.add_answers(attempt, lost());
        let old = world.last_read();
        assert_eq!(world.reservations.held(DOCS), Some(Held::Waiting));
        world.reconnect();
        assert_eq!(
            world.reservations.held(DOCS),
            Some(Held::Unknown { checking: false })
        );
        let row = || {
            overview(vec![added_row(
                "plugin-added__teamdocs",
                DOCS,
                Health::AuthRequired,
            )])
        };
        world.overview_answers(old, Some(row()));
        assert_eq!(
            world.reservations.held(DOCS),
            Some(Held::Unknown { checking: false }),
            "a late answer from the old link"
        );
        // A read the new link's watch sends settles nothing by itself.
        let watch = world.clock.overview_sent();
        world.overview_answers(watch, Some(row()));
        assert!(world.reservations.held(DOCS).is_some());
        let steps = world.reservations.check_again(DOCS);
        world.run(steps);
        assert_eq!(
            world.reservations.held(DOCS),
            Some(Held::Unknown { checking: true })
        );
        let rows = if in_list { row() } else { overview(Vec::new()) };
        world.overview_answers(world.last_read(), Some(rows));
        assert_eq!(world.reservations.held(DOCS), None);
        assert_eq!(
            world.dialog.notice(),
            Some(if in_list {
                &Notice::InList
            } else {
                &Notice::MaybeNotAdded
            })
        );
        assert_eq!(world.calls.writes(), 1);
        assert_eq!(world.calls.overviews, 2);
    }

    // A Check again out at the change isn't left showing as out, and its
    // late answer settles nothing.
    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.add_answers(attempt, lost());
    world.overview_answers(world.last_read(), None);
    let steps = world.reservations.check_again(DOCS);
    world.run(steps);
    let check = world.last_read();
    world.reconnect();
    assert_eq!(
        world.reservations.held(DOCS),
        Some(Held::Unknown { checking: false })
    );
    world.overview_answers(check, Some(overview(Vec::new())));
    assert!(world.reservations.held(DOCS).is_some());
    assert_eq!(world.reservations.check_again(DOCS).len(), 1);
}

/// An add still out when the link changes keeps the address held until its
/// own completion, a lost one here, which reads the overview once on the
/// new link; that read settles it.
#[test]
fn an_add_out_across_a_reconnect_ends_with_its_own_completion() {
    let mut world = World::new();
    world.form(DOCS, Method::Anonymous);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.reconnect();
    assert_eq!(world.reservations.held(DOCS), Some(Held::Waiting));
    assert!(world.dialog.pending());
    world.add_answers(attempt, lost());
    assert!(!world.dialog.pending());
    assert_eq!(world.calls.overviews, 1);
    world.overview_answers(world.last_read(), Some(overview(Vec::new())));
    assert_eq!(world.reservations.held(DOCS), None);
    assert_eq!(world.dialog.notice(), Some(&Notice::MaybeNotAdded));
}

/// After a browser add, a link change ends Sign in… for good, whether the
/// server was listed before it or not: neither a late listing from before
/// nor a fresh identical one brings it back. An opening whose link stayed
/// keeps offering it.
#[test]
fn a_reconnect_ends_sign_in_for_a_listed_or_unlisted_server() {
    let row = || {
        overview(vec![added_row(
            "plugin-added__teamdocs",
            DOCS,
            Health::AuthRequired,
        )])
    };
    for established in [false, true] {
        let mut world = World::new();
        world.form(DOCS, Method::Browser);
        world.review("Team docs", &[]);
        let attempt = world.press().unwrap();
        world.add_answers(attempt, added("plugin-added__teamdocs", "auth_required"));
        let first = world.last_read();
        let late = if established {
            world.overview_answers(first, Some(row()));
            assert!(world.dialog.identity().unwrap().may_sign_in());
            world.clock.overview_sent()
        } else {
            first
        };
        world.reconnect();
        let identity = world.dialog.identity().unwrap();
        assert_eq!(identity.shows(), Shows::Unconfirmed, "{established}");
        assert!(!identity.may_sign_in(), "{established}");
        world.overview_answers(late, Some(row()));
        let fresh = world.clock.overview_sent();
        world.overview_answers(fresh, Some(row()));
        let identity = world.dialog.identity().unwrap();
        assert_eq!(identity.shows(), Shows::Unconfirmed, "{established}");
        assert!(!world.dialog.check_overview(), "{established}");
        assert_eq!(world.calls.writes(), 1);
    }

    let mut world = World::new();
    world.form(DOCS, Method::Browser);
    world.review("Team docs", &[]);
    let attempt = world.press().unwrap();
    world.add_answers(attempt, added("plugin-added__teamdocs", "auth_required"));
    world.overview_answers(world.last_read(), Some(row()));
    let fresh = world.clock.overview_sent();
    world.overview_answers(fresh, Some(row()));
    assert!(world.dialog.identity().unwrap().may_sign_in());
}
