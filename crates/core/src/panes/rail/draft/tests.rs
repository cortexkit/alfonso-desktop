use super::super::fixture::{alfonso, fleet, placed};
use crate::model::Model;
use crate::panes::rail::{Choice, Mark, RailList, Sort, Tree};

/// Studio holds the projects app, bay and core and its head with no
/// project; Other holds dock; one Alfonso has no workspace.
fn model() -> Model {
    let studio = Some(("w", "Studio"));
    fleet(vec![
        placed(alfonso("a", "a"), studio, Some(("a", "app"))),
        placed(alfonso("b", "b"), studio, Some(("b", "bay"))),
        placed(alfonso("c", "c"), studio, Some(("c", "core"))),
        placed(alfonso("h", "h"), studio, None),
        placed(alfonso("d", "d"), Some(("v", "Other")), Some(("d", "dock"))),
        alfonso("n", "n"),
    ])
}

fn project(id: &str) -> Choice {
    Choice::Project(id.into())
}

fn workspace(id: &str) -> Choice {
    Choice::Workspace(id.into())
}

fn chosen(choices: &[Choice]) -> RailList {
    RailList {
        sort: Sort::Project,
        choices: choices.to_vec(),
    }
}

/// `choices` after pressing each of `presses` in turn.
fn pressed(choices: &[Choice], presses: &[Choice]) -> Vec<Choice> {
    let tree = Tree::new(&model(), None, &[]);
    let mut list = chosen(choices);
    for press in presses {
        list.toggle(press, &tree);
    }
    assert_eq!(list.sort, Sort::Project, "a press never changes the sort");
    list.choices
}

#[test]
fn from_every_workspace_a_press_chooses_just_that_one() {
    assert_eq!(pressed(&[], &[project("b")]), [project("b")]);
    assert_eq!(pressed(&[], &[workspace("w")]), [workspace("w")]);
    assert_eq!(pressed(&[], &[Choice::NoWorkspace]), [Choice::NoWorkspace]);
}

#[test]
fn presses_add_up_and_taking_the_last_off_shows_every_workspace() {
    assert_eq!(
        pressed(&[], &[project("a"), project("d")]),
        [project("a"), project("d")]
    );
    assert_eq!(
        pressed(&[project("a"), project("d")], &[project("a")]),
        [project("d")]
    );
    assert!(pressed(&[project("d")], &[project("d")]).is_empty());
}

#[test]
fn a_workspace_partly_on_pressed_takes_the_place_of_its_projects() {
    let bucket = Choice::NoProject(Some("w".into()));
    assert_eq!(
        pressed(&[project("a"), project("d"), bucket], &[workspace("w")]),
        [project("d"), workspace("w")]
    );
}

#[test]
fn one_project_off_a_whole_workspace_keeps_its_other_known_ones() {
    let tree = Tree::new(&model(), None, &[]);
    // A search showing only bay hides app and core, but they stay chosen.
    assert_eq!(tree.found("bay"), [(1, vec![1])]);
    let mut list = chosen(&[project("d"), workspace("w")]);
    list.toggle(&project("b"), &tree);
    assert_eq!(
        list.choices,
        [
            project("d"),
            project("a"),
            project("c"),
            Choice::NoProject(Some("w".into()))
        ]
    );
    assert_eq!(
        pressed(&[workspace("w"), project("b")], &[project("b")]),
        [
            project("a"),
            project("c"),
            Choice::NoProject(Some("w".into()))
        ],
        "one chosen both ways goes off both ways"
    );
}

#[test]
fn a_whole_workspace_off_takes_everything_under_it() {
    let bucket = Choice::NoProject(Some("w".into()));
    assert_eq!(
        pressed(
            &[workspace("w"), project("a"), project("d"), bucket],
            &[workspace("w")]
        ),
        [project("d")]
    );
}

#[test]
fn clearing_shows_every_workspace_in_the_same_order() {
    let mut list = chosen(&[workspace("w"), project("d")]);
    list.clear();
    assert!(list.is_all());
    assert_eq!(list.sort, Sort::Project);
}

#[test]
fn a_choice_of_some_projects_stays_so_when_more_arrive() {
    let mut model = model();
    let list = chosen(&[project("a"), project("b")]);
    model.agents.push(placed(
        alfonso("e", "e"),
        Some(("w", "Studio")),
        Some(("e", "east")),
    ));
    let tree = Tree::new(&model, None, &list.choices);
    assert_eq!(tree.mark(&workspace("w"), &list.choices), Mark::Part);
    assert_eq!(tree.mark(&project("e"), &list.choices), Mark::Off);
    assert!(!list.admits(model.agents.last().unwrap()));
    assert_eq!(list.showing(&tree).as_deref(), Some("app and bay"));
}

#[test]
fn a_press_addresses_an_id_whatever_its_name_is_now() {
    let mut model = model();
    let before = Tree::new(&model, None, &[]);
    for agent in &mut model.agents {
        if let Some(workspace) = &mut agent.workspace {
            workspace.name = workspace.name.replace("Studio", "Atelier");
        }
    }
    let after = Tree::new(&model, None, &[]);
    let mut list = RailList::default();
    list.toggle(&before.branches[1].choice, &after);
    assert_eq!(list.choices, [workspace("w")]);
    assert_eq!(list.showing(&after).as_deref(), Some("Atelier"));
}

fn showing(choices: &[Choice]) -> Option<String> {
    chosen(choices).showing(&Tree::new(&model(), None, &[]))
}

#[test]
fn the_summary_names_up_to_three_known_choices_or_counts_them_by_kind() {
    assert_eq!(showing(&[]), None);
    assert_eq!(showing(&[workspace("w")]).as_deref(), Some("Studio"));
    assert_eq!(showing(&[project("a")]).as_deref(), Some("app"));
    assert_eq!(
        showing(&[Choice::NoWorkspace]).as_deref(),
        Some("No workspace")
    );
    assert_eq!(
        showing(&[Choice::NoProject(Some("w".into()))]).as_deref(),
        Some("Studio / No project")
    );
    assert_eq!(
        showing(&[Choice::NoProject(None)]).as_deref(),
        Some("No workspace / No project")
    );
    for unknown in [
        workspace("gone"),
        project("gone"),
        Choice::NoProject(Some("gone".into())),
    ] {
        assert_eq!(
            showing(&[unknown]).as_deref(),
            Some("1 selected"),
            "a name is never made up"
        );
    }
    assert_eq!(
        showing(&[project("a"), project("a")]).as_deref(),
        Some("app")
    );
    assert_eq!(
        showing(&[project("a"), project("gone")]).as_deref(),
        Some("2 projects")
    );
    assert_eq!(
        showing(&[project("a"), Choice::NoProject(Some("w".into()))]).as_deref(),
        Some("app and Studio / No project")
    );
    assert_eq!(
        showing(&[workspace("w"), Choice::NoWorkspace]).as_deref(),
        Some("Studio and No workspace")
    );
    assert_eq!(
        showing(&[workspace("w"), project("d")]).as_deref(),
        Some("Studio and dock")
    );
    assert_eq!(
        showing(&[workspace("w"), project("a"), project("b")]).as_deref(),
        Some("Studio"),
        "a whole workspace takes in its projects"
    );
}

#[test]
fn the_foot_counts_the_choices_that_count() {
    let tree = Tree::new(&model(), None, &[]);
    assert_eq!(chosen(&[]).foot(&tree), "All workspaces");
    assert_eq!(
        chosen(&[workspace("w"), project("a")]).foot(&tree),
        "1 selected"
    );
    assert_eq!(
        chosen(&[project("a"), project("b"), project("d")]).foot(&tree),
        "3 selected"
    );
}

#[test]
fn four_named_workspaces_are_counted_rather_than_listing_their_names() {
    let model = fleet(
        ["Studio", "Workshop", "Garden", "Dock"]
            .into_iter()
            .map(|name| placed(alfonso(name, name), Some((name, name)), None))
            .collect(),
    );
    let list = chosen(&[
        workspace("Studio"),
        workspace("Workshop"),
        workspace("Garden"),
        workspace("Dock"),
    ]);
    let tree = Tree::new(&model, None, &[]);
    assert_eq!(list.showing(&tree).as_deref(), Some("4 workspaces"));
}
