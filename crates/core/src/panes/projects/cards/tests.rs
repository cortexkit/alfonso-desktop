use std::collections::HashSet;

use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use serde_json::{Value, json};

use super::*;
use crate::panes::projects::{Pick, groups};

fn listing(value: Value) -> Listing {
    serde_json::from_value(value).unwrap()
}

/// Workspace A holds five projects and B two, so three to a row A's cards
/// make a full row and a short one.
fn two_workspaces() -> Listing {
    let project = |id: &str, workspace: &str| json!({"projectId": id, "name": id, "workspaceId": workspace, "roots": [format!("/home/me/{id}")]});
    listing(json!({
        "workspaces": [{"workspaceId": "a", "name": "A"}, {"workspaceId": "b", "name": "B"}],
        "projects": [
            project("a1", "a"), project("a2", "a"), project("a3", "a"), project("a4", "a"),
            project("a5", "a"), project("b1", "b"), project("b2", "b"),
        ],
    }))
}

fn card(id: &str) -> Pick {
    Pick::Project(id.into())
}

fn fleet(rows: Value) -> Fleet {
    let reply: AgentFleetIdentityReply = crate::wire::decode(
        &serde_json::to_vec(&json!({"result": {"agents": rows, "generation": 1,
            "incarnation": "test", "logPosition": 0, "token": "test:1", "unchanged": false}}))
        .unwrap(),
    )
    .unwrap();
    let Presence::Present(agents) = reply.agents else {
        panic!("the fleet is complete")
    };
    let mut fleet = Fleet::default();
    fleet.replace(agents);
    fleet
}

fn alfonso(id: &str, name: &str, role: &str, project: &str) -> Value {
    json!({"agentId": id, "displayName": name, "tag": "", "labels": [], "role": role,
        "workspace": {"id": "w", "name": "W"},
        "project": {"id": project, "name": project, "canonicalRoot": "/home/me"}})
}

#[test]
fn arrows_cross_a_row_end_and_stop_on_each_workspace_heading() {
    let list = two_workspaces();
    let groups = groups(&list, "");
    let closed = HashSet::new();
    let lines = lines(&groups, &closed, false, 3);
    let go =
        |from: Option<Pick>, arrow| step(&groups, &lines, &closed, false, from.as_ref(), arrow);
    let a = Pick::Workspace("a".into());
    let b = Pick::Workspace("b".into());
    assert_eq!(
        lines.len(),
        5,
        "A's heading and two rows, B's heading and one"
    );
    // Left and right read on past a row's end, and past a heading.
    assert_eq!(go(Some(card("a3")), Arrow::Right), Step::To(card("a4")));
    assert_eq!(go(Some(card("a4")), Arrow::Left), Step::To(card("a3")));
    assert_eq!(go(Some(card("a5")), Arrow::Right), Step::To(b.clone()));
    assert_eq!(go(Some(card("b2")), Arrow::Right), Step::Stay);
    // Up and down keep the column, or take a shorter row's last card.
    assert_eq!(go(Some(card("a2")), Arrow::Down), Step::To(card("a5")));
    assert_eq!(go(Some(card("a3")), Arrow::Down), Step::To(card("a5")));
    assert_eq!(go(Some(card("a5")), Arrow::Up), Step::To(card("a2")));
    // The heading between two workspaces is a stop of its own.
    assert_eq!(go(Some(card("a5")), Arrow::Down), Step::To(b.clone()));
    assert_eq!(go(Some(b.clone()), Arrow::Down), Step::To(card("b1")));
    assert_eq!(go(Some(card("b2")), Arrow::Up), Step::To(b.clone()));
    assert_eq!(go(Some(b.clone()), Arrow::Up), Step::To(card("a4")));
    assert_eq!(go(Some(a.clone()), Arrow::Up), Step::Stay);
    assert_eq!(go(Some(card("b1")), Arrow::Down), Step::Stay);
    // On a heading, left and right close and open its workspace.
    assert_eq!(go(Some(b.clone()), Arrow::Left), Step::Fold(false));
    assert_eq!(go(Some(b.clone()), Arrow::Right), Step::Fold(true));
    // With nothing picked, down starts at the top and up at the bottom.
    assert_eq!(go(None, Arrow::Down), Step::To(a.clone()));
    assert_eq!(go(None, Arrow::Up), Step::To(card("b2")));
}

#[test]
fn a_closed_workspace_keeps_its_heading_as_a_stop_but_not_its_cards() {
    let list = two_workspaces();
    let groups = groups(&list, "");
    let a = Pick::Workspace("a".into());
    let b = Pick::Workspace("b".into());
    let closed = HashSet::from([a.clone()]);
    let shown = lines(&groups, &closed, false, 3);
    assert_eq!(shown.len(), 3);
    let go = |from: &Pick, arrow| step(&groups, &shown, &closed, false, Some(from), arrow);
    assert_eq!(go(&a, Arrow::Down), Step::To(b.clone()));
    assert_eq!(go(&b, Arrow::Up), Step::To(a.clone()));
    assert_eq!(go(&card("b1"), Arrow::Left), Step::To(b));
    // A search shows the cards of every workspace it finds them in.
    let searching = lines(&groups, &closed, true, 3);
    assert_eq!(searching.len(), 5);
    assert_eq!(
        step(&groups, &searching, &closed, true, Some(&a), Arrow::Down),
        Step::To(card("a1"))
    );
}

#[test]
fn the_number_of_cards_in_a_row_follows_the_room_they_have() {
    // At a 1440-point window: three cards beside the side.
    assert_eq!(cards_width(1440., false), 912.);
    assert_eq!(columns(912.), 3);
    assert_eq!(columns(500.), 2);
    assert_eq!(columns(100.), 1);
    assert!(!narrow(1440.));
    // Too narrow for one card beside the side: the cards fill the pane.
    assert!(narrow(760.));
    assert_eq!(cards_width(760., true), 712.);
    let list = two_workspaces();
    let groups = groups(&list, "");
    assert_eq!(
        lines(&groups, &HashSet::new(), false, 2),
        [
            Line::Heading { group: 0 },
            Line::Cards {
                group: 0,
                from: 0,
                to: 2
            },
            Line::Cards {
                group: 0,
                from: 2,
                to: 4
            },
            Line::Cards {
                group: 0,
                from: 4,
                to: 5
            },
            Line::Heading { group: 1 },
            Line::Cards {
                group: 1,
                from: 0,
                to: 2
            },
        ]
    );
}

/// The repository comes from what an Alfonso's fleet row says about its
/// project, as prefrontal's recorded rows give it, and only from there.
#[test]
fn the_repository_line_names_only_what_a_fleet_row_says_is_on_github() {
    let row = |text: &str| -> references::Project {
        let sample: Value = serde_json::from_str(text).unwrap();
        serde_json::from_value(sample["fleet"]["project"].clone()).unwrap()
    };
    let github = row(include_str!(
        "../../../../../../fixtures/project-information-v1/github.json"
    ));
    let local = row(include_str!(
        "../../../../../../fixtures/project-information-v1/no-remote.json"
    ));
    assert_eq!(
        repository("pj-github", [None, Some(&github)]),
        Some("example-org/example-project".into())
    );
    assert_eq!(repository("pj-no-remote", [Some(&local)]), None);
    // A row about another project says nothing about this one.
    assert_eq!(repository("pj-other", [Some(&github)]), None);
    let mut elsewhere = github.clone();
    elsewhere.repository.as_mut().unwrap().host = "gitlab.com".into();
    assert_eq!(repository("pj-github", [Some(&elsewhere)]), None);

    let project: Project = serde_json::from_value(
        json!({"projectId": "pj-github", "name": "walk-videos", "roots": ["/home/me/Work/walk-videos", "/home/me/x"]}),
    )
    .unwrap();
    assert_eq!(
        place(
            &project,
            Some("ada-example/walk-videos".into()),
            Some("/home/me")
        ),
        Some(Place::Repository("ada-example/walk-videos".into()))
    );
    assert_eq!(
        place(&project, None, Some("/home/me")),
        Some(Place::Folder("~/Work/walk-videos".into()))
    );
    assert_eq!(folder_count(&project), Some("2 folders".into()));
    let bare: Project =
        serde_json::from_value(json!({"projectId": "pj-bare", "name": "bare"})).unwrap();
    assert_eq!(place(&bare, None, None), None);
    assert_eq!(folder_count(&bare), None);
}

#[test]
fn a_card_leads_with_the_head_and_says_who_else_works_there() {
    let list = listing(json!({
        "workspaces": [],
        "projects": [
            {"projectId": "team", "name": "team", "roots": []},
            {"projectId": "empty", "name": "empty", "roots": []},
            {"projectId": "waits", "name": "waits", "roots": ["/w"],
             "rootRecords": [{"root": "/w", "approval": {"state": "unapproved"}}]},
        ],
    }));
    let fleet = fleet(json!([
        alfonso("agent_1", "ALPHA", "hiree", "team"),
        alfonso("agent_2", "ZED", "head", "team"),
        alfonso("agent_3", "BETA", "hiree", "team"),
    ]));
    let rows = groups(&list, "");
    let row = |name: &str| {
        *rows[0]
            .projects
            .iter()
            .find(|row| row.project.name == name)
            .unwrap()
    };
    let team = about(&fleet, row("team").project, |_| None);
    let alfonsos = team.alfonsos.unwrap();
    let first = lead(&alfonsos).unwrap();
    assert_eq!(first.alfonso.display_name, "ZED", "the head leads");
    assert_eq!(first.more, 2);
    let named = who(row("team"), Some(&alfonsos)).unwrap();
    assert_eq!(
        named,
        Who::Named {
            name: "ZED",
            more: 2
        }
    );
    assert_eq!(named.words().as_deref(), Some("and 2 more"));
    let nobody = about(&fleet, row("empty").project, |_| None).alfonsos;
    assert_eq!(nobody.as_deref(), Some(&[][..]));
    assert_eq!(who(row("empty"), nobody.as_deref()), Some(Who::Nobody));
    assert!(lead(nobody.as_deref().unwrap()).is_none());
    // A folder waiting for approval comes first; absent fleet, absent line.
    assert_eq!(who(row("waits"), None), Some(Who::Waiting(1)));
    assert_eq!(who(row("empty"), None), None);
    assert_eq!(
        Who::Waiting(1).words().as_deref(),
        Some("A folder waits for your approval")
    );
}

#[test]
fn a_search_matches_alfonsos_and_repositories_in_every_workspace() {
    let list = two_workspaces();
    let fleet = fleet(json!([
        alfonso("agent_1", "Cedar", "head", "a2"),
        alfonso("agent_2", "Milo", "head", "b1"),
    ]));
    let videos: references::Project = serde_json::from_value(
        json!({"id": "b1", "repository": {"host": "github.com", "owner": "ada-example", "name": "walk-videos"}}),
    )
    .unwrap();
    let fact = |agent: &str| (agent == "agent_2").then_some(&videos);
    let found = |query: &str| -> Vec<Pick> {
        search(&list, query, &fleet, fact)
            .iter()
            .flat_map(|group| {
                std::iter::once(group.group.key()).chain(group.projects.iter().map(|row| row.key()))
            })
            .collect()
    };
    // B has no match, so it folds away.
    assert_eq!(found("cedar"), [Pick::Workspace("a".into()), card("a2")]);
    assert_eq!(
        found("Ada-Example/WALK"),
        [Pick::Workspace("b".into()), card("b1")]
    );
    assert_eq!(
        found("/home/me/a4"),
        [Pick::Workspace("a".into()), card("a4")]
    );
    assert!(found("nothing here").is_empty());
    assert_eq!(found("").len(), 9, "no query keeps every heading and card");
}

#[test]
fn a_repository_is_the_same_in_any_case_and_with_its_address_ending() {
    use super::same_repository;
    assert!(same_repository("ada-example/garden", "Ada-Example/Garden"));
    assert!(same_repository(
        "ada-example/garden.git",
        "ada-example/garden"
    ));
    assert!(!same_repository("ada-example/garden", "oak-example/garden"));
    assert!(!same_repository(
        "ada-example/garden",
        "ada-example/gardens"
    ));
}
