//! The local add, pinned by `fixtures/connections-local-mcp-v1.6`: the
//! overview's program not added yet, the add's exact request, its answers
//! and refusals, and what one opening in local mode lets a press approve.

use serde_json::{Value, json};
use subc_client_rs::CallError;
use subc_protocol::ErrorBody;

use super::*;
use crate::panes::catalog::add_server::dialog::{Blocked, Dialog, Notice, Page};
use crate::panes::catalog::add_server::picks::{self, Candidate, Fact, Standing};
use crate::panes::connections::tools::shared::Stamp;
use crate::wire::connections::add_mcp::{Invalid, Outcome, adopt_reply};
use crate::wire::connections::decode_overview;

const OVERVIEW: &[u8] = fixture_bytes!("connections-local-mcp-v1.6/overview.json");
const NOTES_DIGEST: &str = "90f4d7a90083e5d92f805b22b3450173e39c7a0816afd34445f3b00330559798";
const OTHER_DIGEST: &str = "7b62416d792bd53e468c7c678b51c238d54a092dc9c1c047ca3944d725396b6b";

fn sample(bytes: &[u8]) -> Value {
    serde_json::from_slice(bytes).expect("a pinned sample")
}

fn adopts() -> Value {
    sample(fixture_bytes!(
        "plexus-0.1.23-pretag/connections-local-mcp-v1/adopt.json"
    ))
}

fn refusals() -> Value {
    sample(fixture_bytes!(
        "connections-local-mcp-v1.6/adopt-refusals.json"
    ))
}

/// What the client hands over for a recorded frame.
fn recorded(frame: &Value) -> Result<Vec<u8>, CallError> {
    let body = &frame["body"];
    match frame["type"].as_str() {
        Some("Response") => Ok(serde_json::to_vec(body).unwrap()),
        Some("Error") => {
            let mut error = ErrorBody::new(
                body["code"].as_str().unwrap(),
                body["message"].as_str().unwrap(),
            );
            error.detail = body.get("detail").cloned();
            Err(CallError::Module(error))
        }
        other => panic!("a frame of another type: {other:?}"),
    }
}

fn overview() -> Overview {
    decode_overview(OVERVIEW).unwrap()
}

fn notes() -> NotAdded {
    overview().not_added[0].clone()
}

/// The overview with the not-added row's digest replaced by `digest`.
fn overview_at(digest: &str) -> Overview {
    let mut overview = overview();
    overview.not_added[0].server_digest = digest.to_owned();
    overview
}

fn fleet() -> Vec<Candidate> {
    picks::candidates([
        Fact {
            id: "ada",
            name: "Ada",
            workspace: Some("Studio"),
            standing: Standing::Here { binding: 2 },
        },
        Fact {
            id: "bo",
            name: "Bo",
            workspace: None,
            standing: Standing::Here { binding: 4 },
        },
    ])
}

#[test]
fn the_overview_reads_the_program_not_added_into_its_own_list_and_never_as_a_connection() {
    let overview = overview();
    assert_eq!(
        overview.not_added,
        [NotAdded {
            server: "acme-notes".into(),
            command: "npx".into(),
            args: vec!["-y".into(), "@acme/mcp-notes".into()],
            server_digest: NOTES_DIGEST.into(),
        }]
    );
    assert_eq!(overview.not_added[0].program(), "npx -y @acme/mcp-notes");
    let [files] = overview.connections.as_slice() else {
        panic!("{:?}", overview.connections);
    };
    assert_eq!(files.connection_id, "plugin-added__acme_files");
    // Wrapped as the management surface sends it, it reads the same.
    let wrapped = serde_json::to_vec(&json!({ "result": sample(OVERVIEW) })).unwrap();
    assert_eq!(decode_overview(&wrapped).unwrap(), overview);
}

/// Only a row from the adapter, of a local server, with no connection id,
/// naming a slug, a program and a digest the add could name, is offered.
#[test]
fn a_row_that_is_not_exactly_a_program_not_added_is_not_offered() {
    let changes: [(&str, Value); 7] = [
        ("origin", json!("added")),
        ("kind", json!("remote")),
        ("connection_id", json!("plugin-x")),
        ("server", json!("Acme_Notes")),
        ("server_digest", json!(NOTES_DIGEST.to_uppercase())),
        ("command", json!("")),
        ("args", json!("-y")),
    ];
    for (member, value) in changes {
        let mut body = sample(OVERVIEW);
        body["connections"][1][member] = value;
        let read = decode_overview(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert!(read.not_added.is_empty(), "{member}");
        // With a connection id the row may be a connection; without, it
        // never is.
        if member != "connection_id" {
            assert_eq!(read.connections.len(), 1, "{member}");
        }
    }
}

#[test]
fn an_add_sends_exactly_the_recorded_request() {
    for case in ["no_picks", "with_picks"] {
        let recorded = &adopts()[case]["request"];
        let params = &recorded["params"];
        let picks: Vec<String> = serde_json::from_value(params["picks"].clone()).unwrap();
        let plan = LocalPlan {
            name: params["name"].as_str().unwrap().into(),
            server: params["server"].as_str().unwrap().into(),
            server_digest: params["server_digest"].as_str().unwrap().into(),
            picks,
        };
        let request = plan.request().unwrap();
        let sent: Value = serde_json::from_slice(&request.2).unwrap();
        assert_eq!(sent["method"], recorded["method"], "{case}");
        assert_eq!(sent["params"], *params, "{case}");
    }
}

#[test]
fn an_add_the_service_would_refuse_is_never_built() {
    let plan = |change: fn(&mut LocalPlan)| {
        let mut plan = LocalPlan {
            name: "acme-notes".into(),
            server: "acme-notes".into(),
            server_digest: NOTES_DIGEST.into(),
            picks: Vec::new(),
        };
        change(&mut plan);
        plan.request().err()
    };
    assert_eq!(plan(|_| {}), None);
    assert_eq!(
        plan(|plan| plan.server = "Acme_Files".into()),
        Some(Invalid::Server)
    );
    assert_eq!(
        plan(|plan| plan.server_digest = NOTES_DIGEST.to_uppercase()),
        Some(Invalid::Server)
    );
    assert_eq!(
        plan(|plan| plan.name = " notes".into()),
        Some(Invalid::Name)
    );
    assert_eq!(
        plan(|plan| plan.picks = vec!["ada".into(), "ada".into()]),
        Some(Invalid::Picks)
    );
}

#[test]
fn the_slug_rule_takes_lowercase_words_joined_by_single_hyphens_up_to_64() {
    for ok in ["acme-notes", "a", "notes2", &"a".repeat(64)] {
        assert!(add_mcp::slug_ok(ok), "{ok}");
    }
    for bad in [
        "",
        "Acme-notes",
        "acme--notes",
        "-acme",
        "acme-",
        "acme_notes",
        "acme notes",
        &"a".repeat(65),
    ] {
        assert!(!add_mcp::slug_ok(bad), "{bad}");
    }
}

#[test]
fn each_recorded_answer_reads_as_its_outcome() {
    for case in ["no_picks", "with_picks"] {
        assert!(
            matches!(
                adopt_reply(recorded(&adopts()[case]["reply"])),
                Outcome::Added(_)
            ),
            "{case}"
        );
    }
    let expected = [
        ("adapter_protocol_error", Refusal::AdapterProtocolError),
        ("adapter_unavailable", Refusal::AdapterUnavailable),
        ("invalid_digest", Refusal::InvalidRequest),
        ("invalid_server", Refusal::InvalidRequest),
        (
            "local_server_needs_this_computer",
            Refusal::NeedsThisComputer,
        ),
        ("mixed_forms", Refusal::InvalidRequest),
        (
            "server_already_added",
            Refusal::AlreadyAdded {
                connection_id: Some("plugin-added__acme_files".into()),
            },
        ),
        ("server_changed", Refusal::ServerChanged),
        ("server_name_in_use", Refusal::NameInUse),
        ("server_not_configured", Refusal::ServerNotConfigured),
    ];
    let cases = refusals();
    assert_eq!(cases.as_object().unwrap().len(), expected.len());
    for (case, refusal) in expected {
        assert_eq!(
            adopt_reply(recorded(&cases[case]["reply"])),
            Outcome::Refused(refusal),
            "{case}"
        );
    }
}

#[test]
fn each_local_refusal_has_its_own_words_and_the_rest_the_dialogs_own() {
    assert_eq!(refused(&Refusal::ServerChanged), Some(CHANGED));
    assert_eq!(refused(&Refusal::AdapterUnavailable), Some(UNAVAILABLE));
    assert_eq!(
        refused(&Refusal::AlreadyAdded {
            connection_id: None
        }),
        Some(ALREADY_INSTALLED)
    );
    assert_eq!(refused(&Refusal::NameInUse), Some(NAME_IN_USE));
    assert_eq!(refused(&Refusal::ServerNotConfigured), Some(NOT_CONFIGURED));
    for generic in [
        Refusal::NeedsThisComputer,
        Refusal::AdapterProtocolError,
        Refusal::InvalidRequest,
    ] {
        assert_eq!(refused(&generic), None, "{generic:?}");
    }
}

#[test]
fn a_local_opening_starts_at_its_review_named_by_its_slug() {
    let dialog = Dialog::local(&notes());
    assert_eq!(dialog.page(), Page::Review);
    assert_eq!(dialog.name(), "acme-notes");
    let local = dialog.local_mode().unwrap();
    assert_eq!(local.program(), "npx -y @acme/mcp-notes");
    assert_eq!(local.digest(), NOTES_DIGEST);
    // The address add never approves a local opening.
    assert_eq!(
        dialog.approval(None, &fleet(), Some(1)),
        Err(Blocked::NotReviewing)
    );
}

#[test]
fn a_press_approves_exactly_the_slug_digest_name_and_picks() {
    let fleet = fleet();
    let mut dialog = Dialog::local(&notes());
    let approval = dialog.local_approval(false, &fleet, Some(1)).unwrap();
    assert_eq!(
        approval.plan,
        LocalPlan {
            name: "acme-notes".into(),
            server: "acme-notes".into(),
            server_digest: NOTES_DIGEST.into(),
            picks: Vec::new(),
        }
    );
    assert_eq!(approval.operation, operation(&approval.plan));
    assert_eq!(approval.operation.target, "acme-notes");

    // Another name, pick or digest is another operation.
    dialog.edit_name("notes");
    let renamed = dialog.local_approval(false, &fleet, Some(1)).unwrap();
    assert_ne!(renamed.operation, approval.operation);
    dialog.toggle_pick("ada", &fleet);
    let picked = dialog.local_approval(false, &fleet, Some(1)).unwrap();
    assert_eq!(picked.plan.picks, ["ada"]);
    assert_ne!(picked.operation, renamed.operation);
    assert!(dialog.overview_answered(Stamp::default(), Some(&overview_at(OTHER_DIGEST))));
    let moved = dialog.local_approval(false, &fleet, Some(1)).unwrap();
    assert_eq!(moved.plan.server_digest, OTHER_DIGEST);
    assert_ne!(moved.operation, picked.operation);
}

#[test]
fn a_name_outside_the_slug_rule_or_a_held_slug_blocks_the_press() {
    let fleet = fleet();
    let mut dialog = Dialog::local(&notes());
    dialog.edit_name("Notes");
    assert_eq!(
        dialog.local_approval(false, &fleet, Some(1)),
        Err(Blocked::Name)
    );
    dialog.edit_name("notes");
    assert_eq!(
        dialog.local_approval(true, &fleet, Some(1)),
        Err(Blocked::Waiting)
    );
    assert_eq!(
        dialog.local_approval(false, &fleet, None),
        Err(Blocked::NoLink)
    );
}

fn pressed(dialog: &mut Dialog, attempt: u64) -> LocalApproval {
    let approval = dialog.local_approval(false, &fleet(), Some(1)).unwrap();
    dialog.local_pressed(&approval, attempt);
    assert_eq!(
        dialog.local_approval(false, &fleet(), Some(1)),
        Err(Blocked::Pending)
    );
    approval
}

#[test]
fn a_refusal_as_changed_waits_for_a_new_digest() {
    let mut dialog = Dialog::local(&notes());
    pressed(&mut dialog, 1);
    let after = dialog.local_report(1, &Outcome::Refused(Refusal::ServerChanged));
    assert_eq!(after, After::Nothing);
    assert_eq!(
        dialog.local_approval(false, &fleet(), Some(1)),
        Err(Blocked::Changed)
    );
    // What holds the review back shows with no link too.
    assert_eq!(
        dialog.local_approval(false, &fleet(), None),
        Err(Blocked::Changed)
    );
    // The same settings listed again change nothing.
    dialog.overview_answered(Stamp::default(), Some(&overview()));
    assert_eq!(
        dialog.local_approval(false, &fleet(), Some(1)),
        Err(Blocked::Changed)
    );
    dialog.overview_answered(Stamp::default(), Some(&overview_at(OTHER_DIGEST)));
    let approval = dialog.local_approval(false, &fleet(), Some(1)).unwrap();
    assert_eq!(approval.plan.server_digest, OTHER_DIGEST);
    assert_eq!(dialog.notice(), None);
}

#[test]
fn an_unavailable_adapter_offers_try_again_and_an_answer_to_another_press_is_ignored() {
    let mut dialog = Dialog::local(&notes());
    pressed(&mut dialog, 7);
    assert_eq!(
        dialog.local_report(8, &Outcome::Refused(Refusal::AdapterUnavailable)),
        After::Nothing
    );
    assert!(dialog.pending());
    dialog.local_report(7, &Outcome::Refused(Refusal::AdapterUnavailable));
    assert!(dialog.local_mode().unwrap().retry());
    assert!(dialog.local_approval(false, &fleet(), Some(1)).is_ok());
    // A fresh press is the same add, and no longer reads Try again.
    pressed(&mut dialog, 9);
    assert!(!dialog.local_mode().unwrap().retry());
}

#[test]
fn an_add_already_made_reads_the_overview_and_added_closes() {
    let mut dialog = Dialog::local(&notes());
    pressed(&mut dialog, 1);
    let already = Refusal::AlreadyAdded {
        connection_id: None,
    };
    assert_eq!(
        dialog.local_report(1, &Outcome::Refused(already.clone())),
        After::ReadOverview
    );
    assert_eq!(
        dialog.notice(),
        Some(&Notice::Refused {
            refusal: already,
            key_saved: false
        })
    );
    // No longer listed as not added: Add waits.
    let mut gone = overview();
    gone.not_added.clear();
    dialog.overview_answered(Stamp::default(), Some(&gone));
    assert_eq!(
        dialog.local_approval(false, &fleet(), Some(1)),
        Err(Blocked::NotListed)
    );

    let mut dialog = Dialog::local(&notes());
    pressed(&mut dialog, 2);
    let added = adopt_reply(recorded(&adopts()["no_picks"]["reply"]));
    assert_eq!(dialog.local_report(2, &added), After::Close);
}

#[test]
fn an_unknown_outcome_is_settled_only_by_a_read_sent_after_it() {
    let mut dialog = Dialog::local(&notes());
    pressed(&mut dialog, 1);
    assert_eq!(dialog.local_report(1, &Outcome::Uncertain), After::Settle);
    assert_eq!(
        dialog.local_approval(false, &fleet(), Some(1)),
        Err(Blocked::Unknown)
    );
    let mut clock = crate::panes::connections::tools::shared::Shared::default();
    let early = clock.overview_sent();
    let later = clock.overview_sent();
    dialog.local_settle_sent(later);
    // A read sent before the settling one says nothing of the add.
    dialog.overview_answered(early, Some(&overview()));
    assert_eq!(dialog.notice(), Some(&Notice::Uncertain));
    dialog.overview_answered(later, Some(&overview()));
    assert_eq!(dialog.notice(), Some(&Notice::MaybeNotAdded));
    assert!(dialog.local_approval(false, &fleet(), Some(1)).is_ok());
}

#[test]
fn adds_of_one_slug_are_held_one_at_a_time() {
    let mut adopts = Adopts::default();
    let first = adopts.start("acme-notes").unwrap();
    assert!(adopts.held("acme-notes"));
    assert_eq!(adopts.start("acme-notes"), None);
    assert!(adopts.start("acme-files").is_some());
    adopts.ended(first);
    assert!(!adopts.held("acme-notes"));
}
