use super::*;

use cortexkit_agent_identity::AgentFleetIdentityReply;
use serde_json::{Value, json};

#[test]
fn projects_model_joins_the_combined_sample_without_guessing() {
    let records: Vec<Value> = serde_json::from_str(include_str!(
        "../../../../../fixtures/projects-place-v1/list.json"
    ))
    .unwrap();
    let body = |at: usize| serde_json::to_vec(&records[at]["reply"]).unwrap();
    let registry = listing(&body(0)).unwrap();
    let identities: AgentFleetIdentityReply = crate::wire::decode(&body(1)).unwrap();
    let Presence::Present(agents) = identities.agents else {
        panic!("fixture has a full fleet")
    };
    let mut fleet = Fleet::default();
    let grouped = groups(&registry, "");
    let studio = &grouped[0];
    assert_eq!(studio.group.name(), "Studio");
    assert_eq!(studio.count, Some(1));
    let workspace = studio.group.workspace.unwrap();
    assert_eq!(workspace.root, Some(Some("/fixture/studio".into())));
    assert_eq!(
        workspace.approval.as_ref().unwrap().state,
        ApprovalState::Approved
    );
    let atlas = studio.projects[0].project;
    assert!(tree(&fleet, atlas).is_none());
    fleet.replace(agents);
    assert_eq!(
        workspace_head(&fleet, workspace).unwrap().display_name,
        "Morgan"
    );
    let members = tree(&fleet, atlas).unwrap();
    assert_eq!(members.head.unwrap().display_name, "Mira");
    assert_eq!(members.hired[0].display_name, "Neri");
    assert_eq!(
        domain(&body(2)).unwrap().domain,
        Some(Some("@example/atlas-domain".into()))
    );
    assert_eq!(
        pack(&body(3)).unwrap().pack.unwrap().name,
        "@example/atlas-memory"
    );
    assert_eq!(grouped[1].group.key(), Pick::Unplaced);
    assert_eq!(grouped[1].projects[0].project.name, "Field Notes");
    assert_eq!(grouped[1].projects[0].unapproved(), 1);
    assert_eq!(groups(&registry, "fIeLd")[0].group.key(), Pick::Unplaced);
    assert_eq!(
        groups(&registry, "/FIXTURE/ATLAS")[0].group.name(),
        "Studio"
    );
    assert!(
        groups(&registry, "Studio").is_empty(),
        "workspace name is not a project match"
    );
    fleet
        .agents
        .retain(|_, agent| agent.role != FleetAgentRole::Head);
    let members = tree(&fleet, atlas).unwrap();
    assert!(members.head.is_none());
    assert_eq!(members.hired[0].display_name, "Neri");
}

#[test]
fn projects_partial_rows_and_duplicate_names_do_not_make_up_ids() {
    let list: Listing = serde_json::from_value(json!({
        "workspaces": [{"name":"Unreported"}, {"workspaceId":"wk-garden", "name":"Garden", "root":null}],
        "projects": [{"name":"Plain", "projectId":"pj-plain"}, {"name":"Plain", "projectId":"pj-plain-2"}, {"name":"Other"}]
    })).unwrap();
    let projects = list.projects.as_ref().unwrap();
    assert!(projects[2].rename("Plain", "key").is_none());
    assert!(projects[0].rename("Plain", "key").is_some());
    assert_eq!(
        new_project_id(&list, "   Plain! ", "unused"),
        Some("pj-plain-3".into()),
        "the new id must not identify a listed project"
    );
    assert_eq!(
        new_workspace_id(&list, "Garden", "unused"),
        Some("wk-garden-2".into())
    );
    assert_eq!(
        new_workspace_id(&list, "花園", "a9b39f02"),
        Some("wk-a9b39f02".into())
    );
    assert_eq!(
        new_project_id(&list, &format!("{}-long", "x".repeat(47)), "unused").unwrap(),
        format!("pj-{}", "x".repeat(47))
    );
    let rows = groups(&list, "");
    assert_eq!(rows[0].group.name(), "Garden");
    assert_eq!(rows[0].group.workspace.unwrap().root, Some(None));
    assert_eq!(rows[1].group.workspace.unwrap().root, None);
    assert_eq!(rows[1].count, None);
    assert_eq!(rows[2].group.name(), "No workspace");
    assert_eq!(rows[2].projects[0].key(), Pick::ProjectWithoutId(2));
}

#[test]
fn projects_keys_move_between_visible_rows_and_name_disclosure() {
    let list: Listing = serde_json::from_value(json!({
        "workspaces": [{"workspaceId":"a", "name":"A"}],
        "projects": [{"name":"First", "projectId":"1", "workspaceId":"a"}, {"name":"Second", "projectId":"2"}]
    })).unwrap();
    let grouped = groups(&list, "");
    let workspace = Pick::Workspace("a".into());
    let group = Pick::Unplaced;
    let closed = HashSet::from([workspace.clone()]);
    let rows = visible_rows(&grouped, &closed, false);
    assert_eq!(step(&rows, Some(&workspace), true), Some(&group));
    assert_eq!(step(&rows, Some(&group), false), Some(&workspace));
    assert_eq!(step(&rows, None, true), Some(&workspace));
    assert_eq!(
        visible_rows(&grouped, &closed, true)[1],
        Pick::Project("1".into())
    );
    assert_eq!(key("left"), Some(Key::Arrow(cards::Arrow::Left)));
    assert_eq!(key("right"), Some(Key::Arrow(cards::Arrow::Right)));
    assert_eq!(key("enter"), Some(Key::Act));
    assert_eq!(key("/"), Some(Key::Search));
    assert_eq!(key("escape"), Some(Key::Back));
}
