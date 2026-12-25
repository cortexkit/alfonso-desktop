use serde_json::json;

use super::*;

fn kinds(domains: &[&str]) -> Vec<Kind> {
    domains
        .iter()
        .map(|domain| {
            serde_json::from_value(json!({"domain": domain, "sources": ["signed_default"]}))
                .unwrap()
        })
        .collect()
}

#[test]
fn a_project_with_no_folder_starts_on_no_kind_until_the_personal_kind_is_listed() {
    let none = FolderKind {
        domain: None,
        reason: NO_KIND_REASON,
    };
    assert_eq!(starting_kind(None), none);
    let today = kinds(&[super::super::SOFTWARE, "@cortexkit/domain-research"]);
    assert_eq!(starting_kind(Some(&today)), none);
    let later = kinds(&[super::super::SOFTWARE, PERSONAL]);
    assert_eq!(
        starting_kind(Some(&later)),
        FolderKind {
            domain: Some(PERSONAL),
            reason: PERSONAL_REASON,
        }
    );
    assert_eq!(super::super::kind_title(PERSONAL, Some(&later)), "Personal");
}

#[test]
fn a_refused_project_with_no_folder_says_whom_and_what_the_refusal_names() {
    let peer = Failure::PeerTooOld(vec!["bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb".into()]);
    assert_eq!(
        form_refusal(&peer, "Reading list", None, &["Test VM".into()]).unwrap(),
        "Test VM runs an older CortexKit that doesn\u{2019}t know projects without a folder. Update CortexKit there, then add the project. Nothing was added."
    );
    assert_eq!(
        refusal(
            &peer,
            "Reading list",
            None,
            &["Test VM".into(), "Studio".into()]
        )
        .unwrap(),
        "Test VM and Studio run an older CortexKit that doesn\u{2019}t know projects without a folder. Update CortexKit there, then add the project."
    );
    assert!(
        refusal(&peer, "Reading list", None, &[])
            .unwrap()
            .starts_with("One of your computers runs an older CortexKit")
    );
    let taken = Failure::Refusal("project_id_occupied".into());
    assert_eq!(
        form_refusal(&taken, "Reading list", None, &[]).unwrap(),
        "A project named \u{201c}Reading list\u{201d} already exists. Use it, or choose another name. Nothing was added."
    );
    let elsewhere = Failure::Refusal("workspace_conflict".into());
    assert_eq!(
        form_refusal(&elsewhere, "Personal", Some("Studio"), &[]).unwrap(),
        "\u{201c}Personal\u{201d} is already a project in Studio. Choose another name. Nothing was added."
    );
    assert_eq!(
        refusal(&elsewhere, "Personal", None, &[]).unwrap(),
        "\u{201c}Personal\u{201d} is already a project in another workspace. Choose another name."
    );
    // Any other refusal reads as everywhere else.
    for other in [
        Failure::Refusal("operator_declined".into()),
        Failure::Unanswered,
    ] {
        assert_eq!(form_refusal(&other, "Personal", None, &[]), None);
    }
}
