use super::*;
use crate::panes::catalog::add_server::import::{Chosen, Import};
use crate::panes::catalog::add_server::picks::{Fact, Standing, candidates};

/// The one server at an address that `file` names.
fn server(file: &str) -> Reviewed {
    match Import::default().paste(Zeroizing::new(file.to_owned())) {
        Some(Chosen::Server(server)) => server,
        other => panic!("{file} filled in {other:?}"),
    }
}

const DOCS: &str = "https://Docs.Example.test:443/MCP?team=dev";

fn offered() -> Vec<Candidate> {
    candidates([
        Fact {
            id: "ada",
            name: "Ada",
            workspace: Some("Studio"),
            standing: Standing::Here { binding: 1 },
        },
        Fact {
            id: "bo",
            name: "Bo",
            workspace: None,
            standing: Standing::Here { binding: 2 },
        },
    ])
}

#[test]
fn the_pages_go_form_review_and_back_writing_nothing() {
    let mut dialog = Dialog::default();
    assert_eq!(dialog.page(), Page::Form);
    assert!(!dialog.continue_to_review(), "no address yet");
    assert_eq!(dialog.first_problem(), Some(Field::Url));
    dialog.edit_url("ftp://docs.test");
    assert!(!dialog.continue_to_review());
    assert_eq!(dialog.problem(Field::Url), Some(URL_RULE));
    dialog.edit_url("http://[::1]:8080/mcp");
    assert!(dialog.continue_to_review());
    assert_eq!(dialog.page(), Page::Review);
    assert_eq!(dialog.name(), "[::1]", "filled from the typed address");
    assert!(dialog.back());
    dialog.edit_url(DOCS);
    assert!(dialog.continue_to_review());
    assert_eq!(dialog.name(), "docs.example.test", "filled again");
    dialog.edit_name("Team docs");
    dialog.back();
    dialog.edit_url("https://other.test/mcp");
    dialog.continue_to_review();
    assert_eq!(dialog.name(), "Team docs", "a typed name stays");
}

/// A host of more than 64 characters can't be the server's name, so the
/// name stays empty, and Continue waits for the person to enter one.
#[test]
fn a_host_too_long_for_a_name_leaves_it_empty_and_continue_waiting() {
    let mut dialog = Dialog::default();
    dialog.edit_url(&format!("https://{}.test/mcp", "a".repeat(60)));
    assert!(!dialog.continue_to_review());
    assert_eq!(dialog.name(), "");
    assert_eq!(dialog.first_problem(), Some(Field::Name));
    assert_eq!(dialog.problem(Field::Name), Some(NAME_RULE));
    dialog.edit_name("Long docs");
    assert!(dialog.continue_to_review());
    assert!(dialog.approval(None, &offered(), Some(1)).is_ok());
}

/// Leaving the address's field names the server after its host, until the
/// person names it.
#[test]
fn leaving_the_address_names_the_server_until_the_person_does() {
    let mut dialog = Dialog::default();
    assert!(!dialog.name_from_url(), "nothing typed");
    dialog.edit_url("https://mcp.one.test/mcp");
    assert_eq!(dialog.name(), "", "not while it is typed");
    assert!(dialog.name_from_url());
    assert_eq!(dialog.name(), "mcp.one.test");
    dialog.edit_url("https://mcp.two.test/mcp");
    assert!(dialog.name_from_url());
    assert_eq!(dialog.name(), "mcp.two.test");
    dialog.edit_name("Two");
    dialog.edit_url("https://mcp.three.test/mcp");
    assert!(!dialog.name_from_url());
    assert_eq!(dialog.name(), "Two");
}

#[test]
fn every_change_is_a_new_revision_and_a_change_of_request_empties_the_key() {
    let mut dialog = Dialog::default();
    let mut revision = dialog.revision();
    let mut changed = |dialog: &Dialog| {
        let moved = dialog.revision() > revision;
        revision = dialog.revision();
        moved
    };
    assert!(dialog.edit_url(DOCS), "the key field empties");
    assert!(changed(&dialog));
    assert!(!dialog.edit_url(DOCS), "the same text is no change");
    assert!(!changed(&dialog));
    assert!(dialog.choose_method(Method::Key));
    assert!(changed(&dialog));
    assert!(dialog.edit_header("X-API-Key"));
    dialog.edit_name("Docs");
    dialog.key_edited(true);
    assert!(changed(&dialog));
    assert!(dialog.first_problem().is_none());
    assert!(dialog.edit_header("X-Api-Key"), "the key field empties");
    assert!(dialog.first_problem().is_some(), "the key went with it");
    dialog.key_edited(true);
    dialog.choose_method(Method::Anonymous);
    dialog.choose_method(Method::Key);
    assert!(dialog.first_problem().is_some());
    dialog.key_edited(true);
    dialog.edit_url("https://docs.example.test/mcp");
    assert!(dialog.first_problem().is_some());
    let _ = changed(&dialog);
    dialog.key_edited(false);
    assert!(changed(&dialog));
}

#[test]
fn an_imported_server_fills_the_form() {
    let mut dialog = Dialog::default();
    dialog.choose_method(Method::Anonymous);
    let read = server(r#"{"mcpServers": {"Docs\u202e": {"url": "https://docs.test/mcp"}}}"#);
    assert!(dialog.fill(read).is_none(), "no header, no key");
    assert_eq!(dialog.method(), Method::Browser, "the first choice");
    assert_eq!(dialog.url(), "https://docs.test/mcp");
    assert_eq!(dialog.name(), "", "a name that fails the rules stays empty");
    assert!(!dialog.name_from_url(), "and the host never replaces it");
    assert!(!dialog.continue_to_review());
    dialog.edit_name("Docs");
    assert!(dialog.continue_to_review());
    assert!(dialog.approval(None, &offered(), Some(1)).is_ok());

    let with_key = r#"{"mcpServers": {"Docs": {"url": "https://docs.test/mcp", "headers": {"Authorization": "Bearer k"}}}}"#;
    assert!(dialog.fill(server(with_key)).is_none(), "not on the review");
    dialog.back();
    let key = dialog.fill(server(with_key)).unwrap();
    assert_eq!(key.as_str(), "Bearer k");
    assert_eq!(dialog.method(), Method::Key);
    assert_eq!(dialog.header_name(), "Authorization");
    assert!(dialog.first_problem().is_none());

    // A pasted address's own name still follows the address.
    dialog.fill(server("https://mcp.one.test/mcp"));
    assert_eq!(dialog.name(), "mcp.one.test");
    dialog.edit_url("https://mcp.two.test/mcp");
    assert!(dialog.name_from_url());
    assert_eq!(dialog.name(), "mcp.two.test");
}

#[test]
fn a_header_key_needs_a_name_and_a_key() {
    let mut dialog = Dialog::default();
    dialog.edit_url(DOCS);
    dialog.name_from_url();
    assert_eq!(dialog.first_problem(), None);
    dialog.choose_method(Method::Key);
    assert_eq!(dialog.first_problem(), Some(Field::Header));
    dialog.edit_header("Bad header");
    assert_eq!(dialog.problem(Field::Header), Some(HEADER_RULE));
    dialog.edit_header("X-API-Key");
    assert_eq!(dialog.first_problem(), Some(Field::Key));
    assert_eq!(dialog.problem(Field::Key), Some(KEY_RULE));
    dialog.key_edited(true);
    assert_eq!(dialog.first_problem(), None);
}

/// The page lists whoever was picked when it opened first. A pick made on it
/// moves nothing until the person leaves the page and comes back.
#[test]
fn coming_back_to_the_picks_lists_the_picked_ones_first() {
    let mut dialog = Dialog::default();
    dialog.edit_url(DOCS);
    dialog.continue_to_review();
    let listed = |dialog: &Dialog| super::super::picks::ids(&dialog.listed(offered()));
    assert_eq!(listed(&dialog), ["ada", "bo"]);
    assert!(dialog.toggle_pick("bo", &offered()));
    assert_eq!(listed(&dialog), ["ada", "bo"]);
    assert!(dialog.back());
    assert!(dialog.continue_to_review());
    assert_eq!(listed(&dialog), ["bo", "ada"]);
    assert_eq!(listed(&dialog.moved()), ["bo", "ada"]);
    assert!(dialog.toggle_pick("bo", &offered()));
    assert_eq!(listed(&dialog), ["bo", "ada"]);
}

#[test]
fn picks_follow_the_lists_order_and_are_checked_against_it() {
    let mut dialog = Dialog::default();
    dialog.edit_url(DOCS);
    dialog.continue_to_review();
    let offered = offered();
    assert!(dialog.toggle_pick("bo", &offered));
    assert!(dialog.toggle_pick("ada", &offered));
    assert!(!dialog.toggle_pick("nobody", &offered));
    let approval = dialog.approval(None, &offered, Some(1)).unwrap();
    assert_eq!(approval.plan.picks, ["ada", "bo"]);
    let renamed = candidates([Fact {
        id: "ada",
        name: "Ada",
        workspace: Some("Annex"),
        standing: Standing::Here { binding: 1 },
    }]);
    assert_eq!(
        dialog.approval(None, &renamed, Some(1)).unwrap_err(),
        Blocked::Picks(vec!["ada".into(), "bo".into()])
    );
    assert!(dialog.toggle_pick("bo", &offered));
    assert!(dialog.approval(None, &offered, Some(1)).is_ok());
    // No picks is a choice too.
    assert!(dialog.toggle_pick("ada", &offered));
    assert!(
        dialog
            .approval(None, &offered, Some(1))
            .unwrap()
            .plan
            .picks
            .is_empty()
    );
}

#[test]
fn a_moved_opening_keeps_the_request_but_no_key_or_approval() {
    let mut dialog = Dialog::default();
    dialog.edit_url(DOCS);
    dialog.choose_method(Method::Key);
    dialog.edit_header("X-API-Key");
    dialog.key_edited(true);
    dialog.continue_to_review();
    dialog.edit_name("Team docs");
    let moved = dialog.moved();
    assert_ne!(moved.opening(), dialog.opening());
    assert_eq!(moved.page(), Page::Review);
    assert_eq!(moved.url(), DOCS);
    assert_eq!(moved.name(), "Team docs");
    assert_eq!(moved.header_name(), "X-API-Key");
    assert!(!moved.pending());
    assert_eq!(
        moved.approval(None, &offered(), Some(1)).unwrap_err(),
        Blocked::Key
    );
}
