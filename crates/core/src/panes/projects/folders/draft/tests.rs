use std::time::Instant;

use super::*;
use crate::panes::projects::folders::cooldown::Cooldowns;
use crate::wire::projects::github::{AccountType, Declined, Installation, Page, Read, Repository};

const ME: &str = "ada";

fn accounts() -> Vec<Installation> {
    vec![Installation {
        installation_id: 1,
        account_login: "studio-labs".into(),
        account_type: AccountType::Organization,
        contents_read: true,
    }]
}

/// A draft on GitHub with `studio-labs/garden` chosen.
fn github(cooldowns: &mut Cooldowns) -> Draft {
    let now = Instant::now();
    let mut draft = Draft::default();
    draft.set_start(StartWith::GithubRepository);
    read_accounts(&mut draft, cooldowns);
    assert!(draft.choose_account(1));
    let out = draft.github.next_read(ME, cooldowns).unwrap();
    let page = Page {
        repositories: vec![Repository {
            full_name: "studio-labs/garden".into(),
            default_branch: "main".into(),
            private: true,
        }],
        cursor: None,
    };
    assert!(
        draft
            .github
            .answer_repositories(out.ticket, Read::Listed(page), ME, cooldowns, now)
    );
    assert!(draft.choose_repository("studio-labs/garden"));
    draft
}

fn read_accounts(draft: &mut Draft, cooldowns: &mut Cooldowns) {
    let out = draft.github.next_read(ME, cooldowns).unwrap();
    assert!(draft.github.answer_accounts(
        out.ticket,
        Read::Listed(accounts()),
        ME,
        cooldowns,
        Instant::now()
    ));
}

#[test]
fn project_folders_an_existing_folder_and_no_folder_start_no_job() {
    let mut draft = Draft::default();
    assert_eq!(draft.start(), StartWith::ExistingFolder);
    assert_eq!(draft.source(), Err(Hold::NoJob));
    draft.set_start(StartWith::NoFolder);
    assert_eq!(draft.source(), Err(Hold::NoJob));
    assert_eq!(draft.note(), None);
}

#[test]
fn project_folders_a_new_empty_folder_needs_a_name_the_rules_allow() {
    let mut draft = Draft::default();
    draft.set_start(StartWith::NewEmptyFolder);
    assert_eq!(draft.source(), Err(Hold::Name(NameRule::Empty)));
    assert_eq!(draft.note(), None, "an empty field shows no notice yet");
    draft.edit_name("notes ");
    assert_eq!(draft.source(), Err(Hold::Name(NameRule::EdgeSpace)));
    let note = draft.note().unwrap();
    assert_eq!(note.title, "Choose a valid folder name.");
    draft.edit_name("notes");
    assert_eq!(draft.source(), Ok(NewSource::Empty));
    assert_eq!(draft.note(), None);
}

#[test]
fn project_folders_a_refused_address_holds_add_and_suggests_nothing() {
    let mut draft = Draft::default();
    draft.set_start(StartWith::PublicAddress);
    for text in [
        "https://user@example.org/garden.git",
        "https://example.org/garden.git?x=1",
        "https://example.org/garden.git#main",
        "https://example.org/gar\u{1}den.git",
        "http://example.org/garden.git",
    ] {
        draft.edit_address(text);
        assert!(
            matches!(draft.source(), Err(Hold::Address(_))),
            "{text:?}: nothing can be sent"
        );
        assert_eq!(draft.name().text(), "", "{text:?}");
    }
    draft.edit_address("https://example.org/studio/garden.git");
    assert_eq!(draft.name().text(), "garden");
    let Ok(NewSource::Address(address)) = draft.source() else {
        panic!("a public address")
    };
    assert_eq!(address.as_str(), "https://example.org/studio/garden.git");
    draft.edit_name("my garden");
    draft.edit_address("https://example.org/studio/seeds.git");
    assert_eq!(draft.name().text(), "my garden", "an edited name stays");
}

#[test]
fn project_folders_a_github_source_needs_a_repository_and_suggests_its_name() {
    let mut cooldowns = Cooldowns::default();
    let mut draft = Draft::default();
    draft.set_start(StartWith::GithubRepository);
    assert_eq!(draft.source(), Err(Hold::Repository));
    let draft = github(&mut cooldowns);
    assert_eq!(draft.name().text(), "garden");
    assert_eq!(
        draft.source(),
        Ok(NewSource::Github {
            installation_id: 1,
            repository: "studio-labs/garden".into()
        })
    );
}

#[test]
fn project_folders_another_start_with_choice_drops_what_github_read() {
    let mut cooldowns = Cooldowns::default();
    let mut draft = github(&mut cooldowns);
    draft.set_start(StartWith::PublicAddress);
    draft.set_start(StartWith::GithubRepository);
    assert_eq!(draft.source(), Err(Hold::Repository));
    assert!(draft.github.accounts().is_empty());
    assert_eq!(draft.name().text(), "", "the suggestion went with it");
}

#[test]
fn project_folders_folder_exists_holds_add_until_the_name_or_computer_changes() {
    let mut draft = Draft::default();
    draft.set_start(StartWith::NewEmptyFolder);
    draft.edit_name("notes");
    draft.refused(Refusal::FolderExists);
    assert_eq!(draft.source(), Err(Hold::Blocked(Block::Exists)));
    let note = draft.note().unwrap();
    assert_eq!(note.title, "A folder named notes already exists.");
    assert_eq!(
        note.body.as_deref(),
        Some("Choose another name, or start with the existing folder.")
    );
    draft.edit_address("https://example.org/notes.git");
    assert_eq!(
        draft.block(),
        Some(Block::Exists),
        "the address isn't the name"
    );
    draft.edit_name("notes");
    assert_eq!(
        draft.block(),
        None,
        "a name change ends it, even to the same name"
    );
    draft.refused(Refusal::FolderExists);
    draft.computer_changed();
    assert_eq!(draft.block(), None);
    assert_eq!(draft.source(), Ok(NewSource::Empty));
}

#[test]
fn project_folders_url_not_public_holds_add_until_the_address_or_choice_changes() {
    let mut draft = Draft::default();
    draft.set_start(StartWith::PublicAddress);
    draft.edit_address("https://example.org/studio/garden.git");
    draft.failed(&FailReason::UrlNotPublic);
    assert_eq!(draft.source(), Err(Hold::Blocked(Block::Private)));
    assert_eq!(
        draft.note().unwrap().title,
        "This address isn\u{2019}t public."
    );
    draft.edit_name("garden2");
    draft.computer_changed();
    assert_eq!(
        draft.block(),
        Some(Block::Private),
        "only the address or the choice"
    );
    draft.edit_address("https://example.org/studio/garden.git");
    assert_eq!(draft.block(), None);
    draft.failed(&FailReason::UrlNotPublic);
    draft.set_start(StartWith::NewEmptyFolder);
    assert_eq!(draft.block(), None);
}

#[test]
fn project_folders_installation_not_bound_needs_a_new_read_and_choice() {
    let mut cooldowns = Cooldowns::default();
    let mut draft = github(&mut cooldowns);
    draft.failed(&FailReason::InstallationNotBound);
    assert_eq!(draft.source(), Err(Hold::Blocked(Block::Unbound)));
    assert!(
        !draft.choose_account(1),
        "the accounts read before were dropped"
    );
    assert_eq!(draft.block(), Some(Block::Unbound));
    read_accounts(&mut draft, &mut cooldowns);
    assert!(draft.choose_account(1));
    assert_eq!(draft.block(), None);
    assert_eq!(draft.source(), Err(Hold::Repository), "the repository too");
    assert_eq!(draft.name().text(), "garden", "safe values stay");
}

#[test]
fn project_folders_a_key_conflict_ends_the_form() {
    let mut draft = Draft::default();
    draft.set_start(StartWith::NewEmptyFolder);
    draft.edit_name("notes");
    draft.refused(Refusal::KeyConflict);
    draft.edit_name("other");
    draft.computer_changed();
    draft.set_start(StartWith::PublicAddress);
    draft.edit_address("https://example.org/a.git");
    assert_eq!(draft.block(), Some(Block::KeyConflict));
    assert_eq!(
        KEY_CONFLICT,
        "This request no longer matches the project. Open the form again."
    );
}

#[test]
fn a_limited_clone_uses_the_reported_wait_without_guessing_a_missing_delay() {
    for (millis, expected) in [
        (Some(1500), "Try again in 2 seconds."),
        (Some(60000), "Try again in 1 minute."),
        (None, "Try again later."),
    ] {
        let note = failure(
            FailReason::RateLimited {
                retry_after: millis.map(std::time::Duration::from_millis),
            },
            "Workshop",
        );
        assert_eq!(note.title, "GitHub asked us to wait.");
        assert_eq!(note.body.as_deref(), Some(expected));
    }
}

#[test]
fn project_folders_resolved_failures_leave_the_form_ready_for_a_new_add() {
    for reason in [FailReason::Interrupted, FailReason::CloneFailed] {
        let mut draft = Draft::default();
        draft.set_start(StartWith::PublicAddress);
        draft.edit_address("https://example.org/studio/garden.git");
        draft.failed(&reason);
        assert!(draft.source().is_ok(), "{reason:?}");
    }
    let mut draft = Draft::default();
    draft.set_start(StartWith::NewEmptyFolder);
    draft.edit_name("notes");
    draft.refused(Refusal::GitMissing);
    assert_eq!(draft.source(), Ok(NewSource::Empty));
    let note = git_missing("Workshop");
    assert_eq!(note.title, "Git isn\u{2019}t installed on Workshop.");
    assert_eq!(note.body.as_deref(), Some("Install Git, then try again."));
}

#[test]
fn project_folders_unavailable_github_never_switches_the_choice() {
    let mut cooldowns = Cooldowns::default();
    let mut draft = Draft::default();
    draft.set_start(StartWith::GithubRepository);
    let out = draft.github.next_read(ME, &cooldowns).unwrap();
    draft.github.answer_accounts(
        out.ticket,
        Read::Declined(Declined::Unavailable),
        ME,
        &mut cooldowns,
        Instant::now(),
    );
    assert_eq!(draft.start(), StartWith::GithubRepository);
    assert_eq!(draft.source(), Err(Hold::Repository));
}

#[test]
fn project_folders_failures_and_the_foot_have_their_words() {
    let words = |reason| failure(reason, "Workshop").title;
    assert_eq!(
        words(FailReason::InstallationNotBound),
        "This GitHub account isn\u{2019}t connected on Workshop."
    );
    assert_eq!(words(FailReason::Interrupted), "The copy was interrupted.");
    assert_eq!(
        words(FailReason::CloneFailed),
        "Couldn\u{2019}t copy the repository."
    );
    assert_eq!(
        words(FailReason::UrlNotPublic),
        "This address isn\u{2019}t public."
    );
    let clone = NewSource::Github {
        installation_id: 1,
        repository: "studio-labs/garden".into(),
    };
    assert_eq!(
        foot(&NewSource::Empty, "Studio", false),
        (
            "Creates an empty Git repository and approves the folder for Fonsos.".into(),
            "Add and approve"
        )
    );
    assert_eq!(
        foot(&clone, "Studio", false),
        (
            "Clones the repository and approves the folder on Studio.".into(),
            "Add and approve"
        )
    );
    assert_eq!(
        foot(&clone, "Workshop", true),
        (
            "Verify it\u{2019}s you here to clone the repository on Workshop.".into(),
            "Add project\u{2026}"
        )
    );
}
