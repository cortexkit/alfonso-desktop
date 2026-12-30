use super::fixture::{alfonso, archived, drawn, fleet, ids, pending, placed};
use super::{Choice, RailList, Sort, Tree, hidden_words, lay_out, order};
use crate::model::{Model, Workspace};

#[test]
fn each_choice_holds_alfonsos_by_their_placement_alone() {
    let model = fleet(vec![
        placed(alfonso("a", "a"), Some(("w", "Ours")), Some(("p", "proj"))),
        placed(alfonso("h", "h"), Some(("w", "Ours")), None),
        placed(alfonso("l", "l"), None, Some(("q", "loose"))),
        alfonso("n", "n"),
        // A blank id names nothing.
        placed(alfonso("b", "b"), Some(("", "Blank")), Some(("", "blank"))),
    ]);
    let cases: [(Choice, &[&str]); 9] = [
        (Choice::Workspace("w".into()), &["a", "h"]),
        (Choice::Project("p".into()), &["a"]),
        (Choice::Project("q".into()), &["l"]),
        (Choice::NoProject(Some("w".into())), &["h"]),
        (Choice::NoProject(None), &["n", "b"]),
        (Choice::NoWorkspace, &["l", "n", "b"]),
        // A workspace's name, or a project's, is not its id.
        (Choice::Workspace("Ours".into()), &[]),
        (Choice::Project("proj".into()), &[]),
        (Choice::Workspace(String::new()), &[]),
    ];
    for (choice, holds) in cases {
        let held: Vec<&str> = model
            .agents
            .iter()
            .filter(|agent| choice.holds(agent))
            .map(|agent| agent.id.as_str())
            .collect();
        assert_eq!(held, holds, "{choice:?}");
    }
    let all = RailList::default();
    assert!(all.is_all());
    assert!(model.agents.iter().all(|agent| all.admits(agent)));
}

/// Moves the Alfonsos of project `p` into the workspace `to`.
fn move_project(model: &mut Model, to: (&str, &str)) {
    for agent in &mut model.agents {
        if agent.project_id.as_deref() == Some("p") {
            agent.workspace = Some(Workspace {
                id: to.0.into(),
                name: to.1.into(),
            });
        }
    }
}

#[test]
fn a_project_moved_into_a_chosen_workspace_stays_chosen_and_counts_once() {
    let studio = ("w", "Studio");
    let other = ("v", "Other");
    let mut model = fleet(vec![
        placed(alfonso("w1", "W one"), Some(studio), None),
        placed(alfonso("w2", "W two"), Some(studio), Some(("q", "quay"))),
        placed(alfonso("p1", "P one"), Some(other), Some(("p", "proj"))),
        placed(alfonso("p2", "P two"), Some(other), Some(("p", "proj"))),
        placed(alfonso("v1", "V one"), Some(other), None),
    ]);
    let chosen = RailList {
        sort: Sort::Name,
        choices: vec![Choice::Workspace("w".into()), Choice::Project("p".into())],
    };
    let admitted = |model: &Model| {
        model
            .agents
            .iter()
            .filter(|agent| chosen.admits(agent))
            .count()
    };
    let tree = |model: &Model| Tree::new(model, None, &chosen.choices);

    assert_eq!(
        drawn(&lay_out(&model, &chosen, &[])),
        ["# Other", "p1", "p2", "# Studio", "w1", "w2"]
    );
    assert_eq!(
        chosen.showing(&tree(&model)).as_deref(),
        Some("Studio and proj")
    );

    move_project(&mut model, studio);
    assert_eq!(
        drawn(&lay_out(&model, &chosen, &[])),
        ["# Studio", "p1", "p2", "w1", "w2"],
        "inside the workspace each Fonso is listed once"
    );
    assert_eq!(admitted(&model), 4);
    assert_eq!(chosen.counted(&tree(&model)), [&chosen.choices[0]]);
    assert_eq!(chosen.showing(&tree(&model)).as_deref(), Some("Studio"));
    assert_eq!(chosen.foot(&tree(&model)), "1 selected");

    move_project(&mut model, other);
    assert_eq!(
        drawn(&lay_out(&model, &chosen, &[])),
        ["# Other", "p1", "p2", "# Studio", "w1", "w2"],
        "moved out again, the project is still chosen"
    );
    assert_eq!(admitted(&model), 4);
    let mut off = chosen.clone();
    off.toggle(&Choice::Workspace("w".into()), &tree(&model));
    assert_eq!(
        off.choices,
        [Choice::Project("p".into())],
        "outside the workspace, the project outlives it"
    );

    move_project(&mut model, studio);
    let mut off = chosen.clone();
    off.toggle(&Choice::Workspace("w".into()), &tree(&model));
    assert!(
        off.is_all(),
        "unchecking the workspace takes the project inside it too"
    );
    assert_eq!(off.sort, Sort::Name);
    assert_eq!(ids(&order(&model, &off)).len(), 5);
}

#[test]
fn hidden_counts_only_active_fonsos_that_are_not_visible() {
    let mut model = fleet(vec![
        placed(
            alfonso("a", "A"),
            Some(("first", "First")),
            Some(("p", "One")),
        ),
        placed(
            pending(alfonso("b", "B"), 4),
            Some(("first", "First")),
            None,
        ),
        pending(alfonso("c", "C"), 2),
        alfonso("d", "D"),
        archived(pending(alfonso("gone", "Gone"), 1)),
    ]);
    let mut list = RailList {
        choices: vec![Choice::Workspace("first".into())],
        ..RailList::default()
    };
    let rail = lay_out(&model, &list, &[]);
    assert_eq!((rail.hidden, rail.hidden_waiting), (2, 1));
    let shown = ["c", "c", "gone"];
    let rail = lay_out(&model, &list, &shown);
    assert_eq!((rail.hidden, rail.hidden_waiting), (1, 0));
    let words = hidden_words(&list, rail.hidden, rail.hidden_waiting).unwrap();
    assert_eq!(words.visible, "1 more elsewhere");
    assert_eq!(words.spoken, "1 more in another workspace");

    list.choices = vec![Choice::Project("p".into())];
    let rail = lay_out(&model, &list, &shown);
    assert_eq!((rail.hidden, rail.hidden_waiting), (2, 1));
    let words = hidden_words(&list, rail.hidden, rail.hidden_waiting).unwrap();
    assert_eq!(words.visible, "2 more, 1 waits for you");
    assert_eq!(words.spoken, "2 more hidden by the filter, 1 waits for you");

    model
        .agents
        .retain(|agent| !matches!(agent.id.as_str(), "b" | "d"));
    let hidden = lay_out(&model, &list, &shown).hidden;
    assert_eq!(hidden, 0);
    assert!(hidden_words(&list, hidden, 0).is_none());
    assert_eq!(lay_out(&model, &RailList::default(), &[]).hidden, 0);
}
