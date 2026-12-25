use serde_json::json;

use super::*;
use crate::wire::Op;

#[test]
fn project_folders_start_with_lists_the_existing_folder_first_and_no_folder_last() {
    let labels: Vec<_> = start_choices(Form::ExistingWorkspace)
        .iter()
        .map(|start| start.label())
        .collect();
    assert_eq!(
        labels,
        [
            "Existing folder",
            "New empty folder",
            "GitHub repository",
            "Public HTTPS address",
            "No folder",
        ]
    );
    assert_eq!(FIRST, StartWith::ExistingFolder);
    let ruled: Vec<_> = StartWith::ALL
        .iter()
        .filter(|start| start.after_rule())
        .collect();
    assert_eq!(ruled, [&StartWith::NoFolder]);
}

#[test]
fn project_folders_the_new_workspace_form_offers_no_start_with() {
    assert!(
        start_choices(Form::NewWorkspace).is_empty(),
        "the first project keeps its folder choice and no-folder tick"
    );
}

#[test]
fn project_folders_only_a_folder_the_computer_makes_waits_for_its_kind() {
    let waits: Vec<_> = StartWith::ALL
        .into_iter()
        .filter(|start| start.makes_folder())
        .collect();
    assert_eq!(
        waits,
        [
            StartWith::NewEmptyFolder,
            StartWith::GithubRepository,
            StartWith::PublicAddress,
        ]
    );
    assert_eq!(KIND_AFTER, "Choose a kind after adding the project.");
}

fn params(source: &NewSource) -> serde_json::Value {
    let request = crate::wire::projects::folder_jobs::folder_add(
        "wk-studio",
        "garden",
        source.wire(),
        "key-1",
    );
    assert_eq!(request.request().op(), Op::ProjectFolderAdd);
    request.request().params().clone()
}

#[test]
fn project_folders_send_no_domain_and_a_github_source_names_only_its_account_and_repository() {
    let github = NewSource::Github {
        installation_id: 42,
        repository: "studio-labs/garden".into(),
    };
    assert_eq!(
        params(&github),
        json!({
            "workspace_id": "wk-studio",
            "name": "garden",
            "request_key": "key-1",
            "source": {
                "kind": "github",
                "installation_id": 42,
                "repository": "studio-labs/garden",
            },
        })
    );
    let empty = params(&NewSource::Empty);
    assert_eq!(empty["source"], json!({"kind": "empty"}));
    let address = address::check("https://example.org/studio/garden.git").unwrap();
    let url = params(&NewSource::Address(address));
    assert_eq!(
        url["source"],
        json!({"kind": "url", "url": "https://example.org/studio/garden.git"})
    );
    for sent in [empty, url] {
        assert!(sent.get("domain").is_none(), "{sent}");
    }
}

#[test]
fn project_folders_a_source_shows_its_repository_and_hides_an_address_from_logs() {
    let address = address::check("https://example.org/studio/garden.git").unwrap();
    let url = NewSource::Address(address);
    assert_eq!(
        url.repository(),
        Some("https://example.org/studio/garden.git")
    );
    assert!(!format!("{url:?}").contains("example.org"));
    let github = NewSource::Github {
        installation_id: 7,
        repository: "studio-labs/garden".into(),
    };
    assert_eq!(github.repository(), Some("studio-labs/garden"));
    assert!(github.clones() && url.clones());
    assert_eq!(NewSource::Empty.repository(), None);
    assert!(!NewSource::Empty.clones());
}

#[test]
fn project_folders_destination_keeps_the_root_as_spelled_and_uses_its_own_separator() {
    let shown = |root, name| {
        let at = destination(root, name);
        format!("{}{}{}", at.root, at.separator, at.name)
    };
    assert_eq!(
        shown("~/Work/Projects/", "garden"),
        "~/Work/Projects/garden"
    );
    assert_eq!(shown("/srv/work", "garden"), "/srv/work/garden");
    assert_eq!(
        shown("D:\\Work\\Projects", "garden"),
        "D:\\Work\\Projects\\garden"
    );
    assert_eq!(shown("D:\\Work\\", "garden"), "D:\\Work\\garden");
    assert_eq!(destination("/srv/work", "garden").root, "/srv/work");
}
