use serde_json::json;

use super::*;
use crate::model::Workspace;
use crate::wire::artifacts::Owner;

/// The sample fleet with its first two Alfonsos placed: `a` in project
/// `p` of workspace `w`, `b` in project `q` of workspace `v`. The others
/// stand in no workspace and no project.
fn fleet() -> (Model, String, String) {
    let mut model = Model::sample(0);
    let place = |agent: &mut crate::model::Agent, workspace: &str, project: &str| {
        agent.workspace = Some(Workspace {
            id: workspace.into(),
            name: workspace.to_uppercase(),
        });
        agent.project_id = Some(project.into());
        agent.project = project.to_uppercase();
    };
    place(&mut model.agents[0], "w", "p");
    place(&mut model.agents[1], "v", "q");
    let (a, b) = (model.agents[0].id.clone(), model.agents[1].id.clone());
    (model, a, b)
}

/// A registry that has answered in full: workspaces `w` and `v`, project
/// `p` in `w`, and project `lone`, with no workspace and no Alfonso.
fn registry() -> Registry {
    serde_json::from_value(json!({
        "workspaces": [
            { "workspaceId": "w", "name": "W" },
            { "workspaceId": "v", "name": "V" },
        ],
        "projects": [
            { "projectId": "p", "name": "P", "workspaceId": "w" },
            { "projectId": "lone", "name": "Lone", "workspaceId": null },
        ],
    }))
    .unwrap()
}

fn scope(workspace: Option<&str>, project: Option<&str>, agent: Option<&str>) -> Scope {
    let id = |id: Option<&str>| id.map(str::to_owned);
    Scope {
        workspace: id(workspace),
        project: id(project),
        agent: id(agent),
    }
}

fn keys(plan: &Plan) -> Vec<(String, Keep)> {
    plan.members
        .iter()
        .map(|member| (member.key(), member.keep))
        .collect()
}

fn workspace(id: &str) -> Choice {
    Choice::Workspace(id.into())
}

fn project(id: &str) -> Choice {
    Choice::Project(id.into())
}

#[test]
fn one_scope_keeps_its_own_key_and_a_union_has_its_own_that_names_no_scope() {
    let every = PlaceFilter::Everything;
    let p = PlaceFilter::Project("p".into());
    let a = PlaceFilter::Alfonso("agent_a".into());
    assert_eq!(view_key(&[], &every), "@||");
    assert_eq!(view_key(&[workspace("w")], &every), "@w||");
    assert_eq!(view_key(&[workspace("w")], &p), "@w|p|");
    assert_eq!(view_key(&[project("p")], &a), "@|p|agent_a");
    assert_eq!(view_key(&[], &a), "@||agent_a");
    assert_eq!(
        view_key(&[workspace("w"), workspace("w")], &every),
        "@w||",
        "a choice made twice is one scope"
    );

    let union = view_key(&[workspace("w"), project("q")], &every);
    assert!(union.starts_with("@@"), "{union}");
    assert_eq!(
        union,
        view_key(&[project("q"), workspace("w")], &every),
        "the order the choices were made in names the same list"
    );
    assert!(is_place(&union));
    assert_eq!(Scope::of_key(&union), None, "a union is never a scope");
    let others = [
        view_key(&[workspace("w"), project("q")], &a),
        view_key(&[workspace("w"), project("r")], &every),
        view_key(&[Choice::NoProject(None)], &every),
        view_key(&[Choice::NoProject(Some("w".into()))], &every),
        view_key(&[Choice::NoWorkspace], &every),
        view_key(&[project("q")], &p),
    ];
    for other in &others {
        assert!(other.starts_with("@@"), "{other}");
        assert_ne!(*other, union);
    }
    // Ids with the characters the keys are made of stay apart, and a scope
    // whose workspace starts with '@' is still a scope.
    let odd = scope(Some("@@x"), Some("a|b"), Some("50%"));
    assert!(!odd.key().starts_with("@@"), "{}", odd.key());
    assert_eq!(Scope::of_key(&odd.key()), Some(odd.clone()));
    let escaped = scope(Some("%7C"), None, None);
    assert_eq!(Scope::of_key(&escaped.key()), Some(escaped));
}

#[test]
fn a_union_key_makes_the_same_plan_again() {
    let (model, a, _) = fleet();
    let list = registry();
    let facts = Facts::new(&model, Some(&list), false);
    let cases = [
        (vec![workspace("v"), project("p")], PlaceFilter::Everything),
        (vec![Choice::NoWorkspace], PlaceFilter::Alfonso(a.clone())),
        (
            vec![Choice::NoProject(Some("w".into())), project("q")],
            PlaceFilter::Everything,
        ),
        (vec![workspace("w")], PlaceFilter::Alfonso(a)),
    ];
    for (choices, filter) in cases {
        let key = view_key(&choices, &filter);
        assert_eq!(
            plan_of_key(&key, &facts),
            Some(plan(&choices, &filter, &facts)),
            "{key}"
        );
    }
    assert_eq!(plan_of_key("agent_aaaaaaaa", &facts), None);
    assert_eq!(plan_of_key("@@not a union", &facts), None);
}

#[test]
fn each_choice_reads_its_own_scope_and_no_project_keeps_the_rows_without_one() {
    let (model, _, _) = fleet();
    let list = registry();
    let facts = Facts::new(&model, Some(&list), false);
    let every = PlaceFilter::Everything;
    assert_eq!(
        keys(&plan(&[workspace("v"), project("p")], &every, &facts)),
        [("@v||".into(), Keep::Every), ("@|p|".into(), Keep::Every)]
    );
    assert_eq!(
        keys(&plan(&[workspace("w"), project("p")], &every, &facts)),
        [("@w||".into(), Keep::Every)],
        "a project in a workspace also chosen is read with it"
    );
    assert_eq!(
        keys(&plan(
            &[Choice::NoProject(Some("v".into()))],
            &every,
            &facts
        )),
        [("@v||".into(), Keep::ProjectLess)]
    );
    assert_eq!(
        keys(&plan(
            &[workspace("v"), Choice::NoProject(Some("v".into()))],
            &every,
            &facts
        )),
        [("@v||".into(), Keep::Every)]
    );
    // No workspace reads the project the registry has with no workspace,
    // though no Alfonso works in it, and the Alfonsos placed nowhere from
    // the one unrestricted list.
    let none = plan(&[Choice::NoWorkspace], &every, &facts);
    assert_eq!(
        keys(&none),
        [
            ("@|lone|".into(), Keep::Every),
            ("@||".into(), Keep::Unplaced)
        ]
    );
    assert_eq!(none.placement, Placement::Known);
    assert_eq!(
        keys(&plan(&[Choice::NoProject(None)], &every, &facts)),
        [("@||".into(), Keep::Unplaced)]
    );
}

#[test]
fn no_workspace_waits_on_the_registry_and_reads_what_the_fleet_places_meanwhile() {
    let (mut model, _, _) = fleet();
    // An Alfonso in a project with no workspace, as its fleet row says.
    model.agents[2].project_id = Some("adrift".into());
    let every = PlaceFilter::Everything;
    let unread = Facts::new(&model, None, false);
    let waiting = plan(&[Choice::NoWorkspace], &every, &unread);
    assert_eq!(waiting.placement, Placement::Pending);
    assert_eq!(
        keys(&waiting),
        [
            ("@|adrift|".into(), Keep::Every),
            ("@||".into(), Keep::Unplaced)
        ]
    );
    let failed = Facts::new(&model, None, true);
    assert_eq!(
        plan(&[Choice::NoWorkspace], &every, &failed).placement,
        Placement::Failed
    );
    let part: Registry = serde_json::from_value(json!({ "projects": [] })).unwrap();
    let answered_in_part = Facts::new(&model, Some(&part), false);
    assert_eq!(
        plan(&[Choice::NoWorkspace], &every, &answered_in_part).placement,
        Placement::Failed,
        "a list without its workspaces can't say which projects have none"
    );
    // A choice that needs no placement waits on nothing.
    assert_eq!(
        plan(&[workspace("w")], &every, &unread).placement,
        Placement::Known
    );
}

#[test]
fn the_refinement_narrows_each_scope_and_never_widens_one() {
    let (model, a, _) = fleet();
    let list = registry();
    let facts = Facts::new(&model, Some(&list), false);
    let alfonso = PlaceFilter::Alfonso(a.clone());
    let refined = plan(
        &[workspace("v"), project("p"), Choice::NoProject(None)],
        &alfonso,
        &facts,
    );
    let scopes: Vec<_> = refined
        .members
        .iter()
        .map(|member| (member.scope.clone(), member.keep))
        .collect();
    assert_eq!(
        scopes,
        [
            (scope(Some("v"), None, Some(&a)), Keep::Every),
            (scope(None, Some("p"), Some(&a)), Keep::Every),
            (scope(None, None, Some(&a)), Keep::Unplaced),
        ]
    );
    let p = PlaceFilter::Project("p".into());
    assert_eq!(
        keys(&plan(&[workspace("w"), workspace("v")], &p, &facts)),
        [("@v|p|".into(), Keep::Every), ("@w|p|".into(), Keep::Every)]
    );
    assert!(
        plan(&[project("q")], &p, &facts).members.is_empty(),
        "another project's list holds none of this one's"
    );
    assert!(
        plan(&[Choice::NoProject(Some("w".into()))], &p, &facts)
            .members
            .is_empty(),
        "rows with no project are in no project"
    );
}

fn row(id: &str, agent: Option<&str>, project: Option<&str>) -> Row {
    Row {
        id: id.into(),
        title: id.into(),
        kind: crate::wire::artifacts::Kind::Text,
        detail: String::new(),
        at: 0,
        artifact: None,
        review: None,
        owner: agent.map(|agent| Owner {
            agent: agent.into(),
            name: agent.into(),
            project: project.map(str::to_owned),
            root: None,
        }),
    }
}

#[test]
fn the_unrestricted_list_keeps_only_rows_without_a_project_of_alfonsos_known_placed_nowhere() {
    let (model, a, _) = fleet();
    let facts = Facts::new(&model, None, false);
    let nowhere = model.agents[2].id.clone();
    let residual = Member::residual();
    assert!(residual.admits(&row("mine", Some(&nowhere), None), &facts));
    assert!(
        !residual.admits(&row("in-p", Some(&nowhere), Some("p")), &facts),
        "a file kept under a project"
    );
    assert!(
        !residual.admits(&row("placed", Some(&a), None), &facts),
        "a Fonso the fleet places in a workspace"
    );
    assert!(
        !residual.admits(&row("retired", Some("agent_gone"), None), &facts),
        "an owner the fleet doesn't know"
    );
    assert!(!residual.admits(&row("nobody", None, None), &facts));
    let bucket = Member {
        scope: scope(Some("w"), None, None),
        keep: Keep::ProjectLess,
    };
    assert!(bucket.admits(&row("x", Some(&a), None), &facts));
    assert!(!bucket.admits(&row("y", Some(&a), Some("p")), &facts));
}

#[test]
fn a_refinement_stays_while_the_choices_take_it_in_or_nobody_knows_where_it_stands() {
    let (mut model, a, b) = fleet();
    let list = registry();
    let alfonso = PlaceFilter::Alfonso(a.clone());
    {
        let facts = Facts::new(&model, Some(&list), false);
        assert!(compatible(&[], &alfonso, &facts));
        assert!(compatible(&[project("p")], &alfonso, &facts));
        assert!(compatible(&[workspace("w")], &alfonso, &facts));
        assert!(!compatible(&[workspace("v")], &alfonso, &facts));
        assert!(compatible(
            &[workspace("v")],
            &PlaceFilter::Alfonso("agent_not_in_fleet".into()),
            &facts
        ));
        let p = PlaceFilter::Project("p".into());
        assert!(compatible(&[workspace("w")], &p, &facts));
        assert!(!compatible(&[workspace("v")], &p, &facts));
        assert!(!compatible(
            &[Choice::NoProject(Some("w".into()))],
            &p,
            &facts
        ));
        let lone = PlaceFilter::Project("lone".into());
        assert!(compatible(&[Choice::NoWorkspace], &lone, &facts));
        assert!(!compatible(&[workspace("w")], &lone, &facts));
        assert!(compatible(
            &[workspace("w")],
            &PlaceFilter::Project("unknown".into()),
            &facts
        ));
        assert!(compatible(
            &[workspace("v")],
            &PlaceFilter::Alfonso(b),
            &facts
        ));
    }
    // A moves from P to Q, in workspace V.
    model.agents[0].project_id = Some("q".into());
    model.agents[0].workspace = model.agents[1].workspace.clone();
    let facts = Facts::new(&model, Some(&list), false);
    assert!(!compatible(&[project("p")], &alfonso, &facts));
    assert!(compatible(&[project("p"), project("q")], &alfonso, &facts));
    assert!(compatible(&[workspace("v")], &alfonso, &facts));
}

/// A project's refinement is kept only where some choice can read it: a
/// chosen project takes in its own id alone and a No project bucket no
/// project, while a workspace takes in a project no one places, read within
/// the workspace. The No workspace bucket keeps a project no one places
/// only until a complete registry leaves it out.
#[test]
fn a_project_refinement_is_kept_only_where_some_choice_can_read_it() {
    let (model, _, _) = fleet();
    let list = registry();
    let known = Facts::new(&model, Some(&list), false);
    let retired = PlaceFilter::Project("retired".into());
    assert!(!compatible(&[project("new")], &retired, &known));
    assert!(compatible(&[project("retired")], &retired, &known));
    assert!(!compatible(
        &[Choice::NoProject(Some("w".into()))],
        &retired,
        &known
    ));
    assert!(!compatible(&[Choice::NoProject(None)], &retired, &known));
    assert!(compatible(&[workspace("w")], &retired, &known));
    assert_eq!(
        keys(&plan(&[workspace("w")], &retired, &known)),
        [("@w|retired|".into(), Keep::Every)],
        "read within the workspace, never wider"
    );
    assert!(compatible(
        &[project("new"), workspace("v")],
        &retired,
        &known
    ));
    assert!(
        !compatible(&[Choice::NoWorkspace], &retired, &known),
        "a complete registry leaves it out"
    );
    assert!(
        plan(&[Choice::NoWorkspace], &retired, &known)
            .members
            .is_empty()
    );
    let unread = Facts::new(&model, None, false);
    assert!(
        compatible(&[Choice::NoWorkspace], &retired, &unread),
        "kept until the registry answers"
    );
    let failed = Facts::new(&model, None, true);
    assert!(compatible(&[Choice::NoWorkspace], &retired, &failed));
}
