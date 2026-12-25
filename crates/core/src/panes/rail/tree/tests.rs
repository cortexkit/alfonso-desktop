use serde_json::json;

use super::super::fixture::{alfonso, fleet, placed};
use super::{Mark, Tree};
use crate::model::Model;
use crate::panes::rail::Choice;
use crate::wire::projects::Listing;

/// The tree as lines: each branch's name, a colon, and its leaves' names.
fn shape(tree: &Tree) -> Vec<String> {
    tree.branches
        .iter()
        .map(|branch| {
            let leaves: Vec<&str> = branch
                .leaves
                .iter()
                .map(|leaf| leaf.name.as_str())
                .collect();
            format!("{}: {}", branch.name, leaves.join(", "))
        })
        .collect()
}

fn registry() -> Listing {
    serde_json::from_value(json!({
        "workspaces": [
            {"workspaceId": "w2", "name": "studio"},
            {"workspaceId": "w1", "name": "Studio"},
            {"workspaceId": "w3", "name": "Empty"},
            {"workspaceId": "", "name": "Blank"},
        ],
        "projects": [
            {"projectId": "p1", "name": "beta", "workspaceId": "w1"},
            {"projectId": "p2", "name": "Alpha", "workspaceId": "w1"},
            {"projectId": "p3", "name": "alpha", "workspaceId": "w1"},
            {"projectId": "p4", "name": "loose", "workspaceId": null},
            {"projectId": "p5", "name": "zed", "workspaceId": "w2"},
            {"projectId": "p6", "name": "astray", "workspaceId": "w9"},
        ],
    }))
    .unwrap()
}

fn model() -> Model {
    fleet(vec![
        placed(
            alfonso("a", "a"),
            Some(("w1", "Old name")),
            Some(("p2", "old")),
        ),
        placed(alfonso("h", "h"), Some(("w1", "Old name")), None),
        alfonso("n", "n"),
        placed(
            alfonso("f", "f"),
            Some(("w2", "studio")),
            Some(("p9", "fleet-only")),
        ),
    ])
}

#[test]
fn the_tree_orders_by_name_then_id_with_its_buckets_last() {
    let tree = Tree::new(&model(), Some(&registry()), &[]);
    assert_eq!(
        shape(&tree),
        [
            "Empty: ",
            "Studio: Alpha, alpha, beta, No project",
            "studio: fleet-only, zed",
            "No workspace: loose, No project",
        ],
        "the registry's names, its empty workspace and the fleet's own project"
    );
    let choices: Vec<&Choice> = tree.branches.iter().map(|branch| &branch.choice).collect();
    assert_eq!(
        choices,
        [
            &Choice::Workspace("w3".into()),
            &Choice::Workspace("w1".into()),
            &Choice::Workspace("w2".into()),
            &Choice::NoWorkspace,
        ]
    );
    assert_eq!(
        tree.branches[1].leaves[0].choice,
        Choice::Project("p2".into())
    );
    assert_eq!(
        tree.branches[1].leaves[3].choice,
        Choice::NoProject(Some("w1".into()))
    );
    assert_eq!(tree.branches[3].leaves[1].choice, Choice::NoProject(None));
    assert_eq!(
        tree.parent(&Choice::Project("p6".into())),
        None,
        "a project placed in a workspace nobody names has no branch"
    );
}

#[test]
fn the_fleet_places_projects_until_the_registry_answers_in_full() {
    let moved = fleet(vec![placed(
        alfonso("a", "a"),
        Some(("w2", "studio")),
        Some(("p1", "beta")),
    )]);
    let full = Tree::new(&moved, Some(&registry()), &[]);
    assert_eq!(
        full.parent(&Choice::Project("p1".into())),
        Some(Choice::Workspace("w1".into())),
        "the registry's placement wins"
    );
    let unread = Tree::new(&moved, None, &[]);
    assert_eq!(shape(&unread), ["studio: beta"]);
    assert_eq!(
        unread.parent(&Choice::Project("p1".into())),
        Some(Choice::Workspace("w2".into()))
    );
    let partial: Listing = serde_json::from_value(json!({
        "projects": [{"projectId": "p1", "name": "beta", "workspaceId": "w1"}],
    }))
    .unwrap();
    assert_eq!(
        Tree::new(&moved, Some(&partial), &[]),
        unread,
        "a list without its workspaces is not used"
    );
    let split = fleet(vec![
        placed(alfonso("b", "b"), Some(("w2", "Two")), Some(("p", "proj"))),
        placed(alfonso("a", "a"), Some(("w1", "One")), Some(("p", "proj"))),
        placed(alfonso("c", "c"), None, Some(("p", "proj"))),
    ]);
    for agents in [
        split.agents.clone(),
        split.agents.iter().rev().cloned().collect(),
    ] {
        assert_eq!(
            Tree::new(&fleet(agents), None, &[]).parent(&Choice::Project("p".into())),
            Some(Choice::Workspace("w1".into())),
            "rows that disagree settle on the least id, not on their order"
        );
    }
}

#[test]
fn a_bucket_kept_by_a_choice_shows_with_no_one_in_it() {
    let model = fleet(vec![placed(
        alfonso("a", "a"),
        Some(("w", "Ours")),
        Some(("p", "proj")),
    )]);
    assert_eq!(shape(&Tree::new(&model, None, &[])), ["Ours: proj"]);
    let kept = [
        Choice::NoProject(Some("w".into())),
        Choice::NoWorkspace,
        Choice::Workspace("gone".into()),
    ];
    assert_eq!(
        shape(&Tree::new(&model, None, &kept)),
        ["Ours: proj, No project", "No workspace: "],
        "a workspace nobody names can't be shown by name"
    );
}

#[test]
fn a_box_is_on_when_its_workspace_is_and_a_workspace_partly_on_for_some() {
    let tree = Tree::new(&model(), Some(&registry()), &[]);
    let (w1, p2, p3) = (
        Choice::Workspace("w1".into()),
        Choice::Project("p2".into()),
        Choice::Project("p3".into()),
    );
    let buckets = Choice::NoProject(Some("w1".into()));
    for choice in [&w1, &p2, &Choice::NoWorkspace, &buckets] {
        assert_eq!(
            tree.mark(choice, &[]),
            Mark::On,
            "all of them, for no choice"
        );
    }
    assert_eq!(Tree::all_mark(&[]), Mark::On);
    let some = [p2.clone()];
    assert_eq!(tree.mark(&w1, &some), Mark::Part);
    assert_eq!(tree.mark(&p2, &some), Mark::On);
    assert_eq!(tree.mark(&p3, &some), Mark::Off);
    assert_eq!(tree.mark(&Choice::NoWorkspace, &some), Mark::Off);
    assert_eq!(Tree::all_mark(&some), Mark::Off);
    let bucket_only = [buckets.clone()];
    assert_eq!(tree.mark(&w1, &bucket_only), Mark::Part);
    let whole = [w1.clone()];
    assert_eq!(tree.mark(&w1, &whole), Mark::On);
    assert_eq!(tree.mark(&p3, &whole), Mark::On);
    assert_eq!(tree.mark(&buckets, &whole), Mark::On);
    assert_eq!(
        tree.mark(&Choice::Workspace("w2".into()), &whole),
        Mark::Off
    );
}

#[test]
fn a_search_shows_a_matching_workspace_whole_or_matching_projects_with_theirs() {
    let tree = Tree::new(&model(), Some(&registry()), &[]);
    assert_eq!(tree.found(""), tree.found("  "));
    assert_eq!(tree.found("").len(), tree.branches.len());
    assert_eq!(
        tree.found("STUD"),
        [(1, vec![0, 1, 2, 3]), (2, vec![0, 1])],
        "each workspace that matches, with everything under it"
    );
    assert_eq!(tree.found("alp"), [(1, vec![0, 1])]);
    assert_eq!(tree.found("no proj"), [(1, vec![3]), (3, vec![1])]);
    assert_eq!(tree.found("no work"), [(3, vec![0, 1])]);
    assert!(tree.found("nothing like it").is_empty());
}
