use super::super::fixture::{
    alfonso, archived, ask, drawn, fleet, heads, hired, ids, pending, placed,
};
use super::{Nest, lay_out, order};
use crate::model::{AgentState, AskKind, Model};
use crate::panes::rail::{Choice, RailList, Sort};

fn sorted(sort: Sort) -> RailList {
    RailList {
        sort,
        choices: Vec::new(),
    }
}

fn rail(model: &Model, sort: Sort) -> Vec<String> {
    drawn(&lay_out(model, &sorted(sort), &[]))
}

/// Three workspaces, two of them with names alike but for case, and
/// Alfonsos with no workspace, with fixed badges.
fn three_workspaces() -> Model {
    let zeta = Some(("w-z", "Zeta"));
    let beta = Some(("w-b", "beta"));
    let big_beta = Some(("w-a", "Beta"));
    let tools = Some(("p-x", "Tools"));
    fleet(vec![
        placed(alfonso("z1", "Mia"), zeta, Some(("p-z", "zapp"))),
        pending(placed(alfonso("b1", "Ann"), beta, None), 2),
        pending(placed(alfonso("a1", "bob"), big_beta, tools), 1),
        pending(
            placed(alfonso("a2", "Al"), big_beta, Some(("p-y", "apps"))),
            3,
        ),
        pending(placed(alfonso("a3", "cy"), big_beta, tools), 3),
        pending(alfonso("n1", "Ned"), 5),
        placed(alfonso("n2", "eve"), None, Some(("p-n", "loose"))),
    ])
}

const BY_ASKS: [&str; 11] = [
    "# Beta",
    "a2",
    "a3",
    "a1",
    "# beta",
    "b1",
    "# Zeta",
    "z1",
    "# No workspace",
    "n1",
    "n2",
];

const BY_NAME: [&str; 11] = [
    "# Beta",
    "a2",
    "a1",
    "a3",
    "# beta",
    "b1",
    "# Zeta",
    "z1",
    "# No workspace",
    "n2",
    "n1",
];

const BY_PROJECT: [&str; 19] = [
    "# Beta",
    "## apps",
    "a2",
    "-",
    "## Tools",
    "a1",
    "a3",
    "-",
    "# beta",
    "b1",
    "# Zeta",
    "## zapp",
    "z1",
    "-",
    "# No workspace",
    "## loose",
    "n2",
    "-",
    "n1",
];

#[test]
fn each_sort_orders_workspaces_by_name_then_id_with_no_workspace_last() {
    let model = three_workspaces();
    assert_eq!(rail(&model, Sort::Asks), BY_ASKS, "highest badge first");
    assert_eq!(rail(&model, Sort::Name), BY_NAME, "names only");
    assert_eq!(
        rail(&model, Sort::Project),
        BY_PROJECT,
        "projects by name, no project last"
    );
    assert_eq!(
        ids(&order(&model, &RailList::default())),
        ["a2", "a3", "a1", "b1", "z1", "n1", "n2"],
        "the keys follow the rows of the default sort"
    );
}

/// Every order of `n` places, by Heap's method.
fn permutations(n: usize) -> Vec<Vec<usize>> {
    let mut places: Vec<usize> = (0..n).collect();
    let mut all = vec![places.clone()];
    let mut counts = vec![0; n];
    let mut i = 1;
    while i < n {
        if counts[i] < i {
            let other = if i % 2 == 0 { 0 } else { counts[i] };
            places.swap(other, i);
            all.push(places.clone());
            counts[i] += 1;
            i = 1;
        } else {
            counts[i] = 0;
            i += 1;
        }
    }
    all
}

#[test]
fn fixed_badges_keep_every_row_in_place_whatever_the_fleets_order_and_activity() {
    let model = three_workspaces();
    let states = [
        AgentState::Working,
        AgentState::Waiting,
        AgentState::Idle,
        AgentState::Unknown,
    ];
    let orders = permutations(model.agents.len());
    assert_eq!(orders.len(), 5040, "every order of seven Fonsos");
    for (turn, places) in orders.iter().enumerate() {
        let mut moved = fleet(places.iter().map(|at| model.agents[*at].clone()).collect());
        for (i, agent) in moved.agents.iter_mut().enumerate() {
            agent.state = states[(turn + i) % states.len()];
            agent.since = ((turn * 7_919 + i * 104_729) % 100_000) as i64;
            agent.status = format!("step {turn}");
        }
        assert_eq!(rail(&moved, Sort::Asks), BY_ASKS, "order {places:?}");
        assert_eq!(rail(&moved, Sort::Name), BY_NAME, "order {places:?}");
        assert_eq!(rail(&moved, Sort::Project), BY_PROJECT, "order {places:?}");
    }
    let reversed = fleet(model.agents.iter().rev().cloned().collect());
    assert_eq!(rail(&reversed, Sort::Project), BY_PROJECT);
}

#[test]
fn most_asks_counts_the_badge_with_parked_asks_and_approvals() {
    let mut model = fleet(vec![
        pending(alfonso("a", "a"), 3),
        alfonso("b", "b"),
        pending(alfonso("c", "c"), 1),
        alfonso("d", "d"),
        pending(alfonso("e", "e"), 0),
    ]);
    model.asks = vec![
        // Kept for later: they come off Prefrontal's count of three.
        ask("a-1", "a", AskKind::Ask, true),
        ask("a-2", "a", AskKind::Ask, true),
        ask("b-1", "b", AskKind::Ask, false),
        ask("b-2", "b", AskKind::Approval, false),
        // Approvals come on top of Prefrontal's count.
        ask("c-1", "c", AskKind::Approval, false),
        ask("d-1", "d", AskKind::Ask, true),
        ask("d-2", "d", AskKind::Ask, true),
        // Listed but not yet counted by Prefrontal.
        ask("e-1", "e", AskKind::Ask, false),
    ];
    let counts = model.need_counts();
    let badges: Vec<usize> = ["a", "b", "c", "d", "e"]
        .iter()
        .map(|id| counts[*id])
        .collect();
    assert_eq!(badges, [1, 2, 2, 0, 1], "the badges the rows show");
    assert_eq!(
        ids(&order(&model, &RailList::default())),
        ["b", "c", "a", "e", "d"]
    );
    assert_eq!(
        ids(&order(&model, &sorted(Sort::Name))),
        ["a", "b", "c", "d", "e"]
    );
}

#[test]
fn equal_names_fall_back_to_the_id_never_to_the_fleets_order() {
    let app = Some(("app-2", "app"));
    let also_app = Some(("app-1", "App"));
    let agents = vec![
        alfonso("e2", "Echo"),
        alfonso("e3", "echo"),
        alfonso("e1", "Echo"),
        placed(alfonso("p2", "Pat"), None, app),
        placed(alfonso("p1", "Pat"), None, also_app),
    ];
    for agents in [agents.clone(), agents.into_iter().rev().collect()] {
        let model = fleet(agents);
        for sort in [Sort::Asks, Sort::Name] {
            assert_eq!(
                ids(&order(&model, &sorted(sort))),
                ["e1", "e2", "e3", "p1", "p2"]
            );
        }
        assert_eq!(
            rail(&model, Sort::Project),
            ["## App", "p1", "-", "## app", "p2", "-", "e1", "e2", "e3"],
            "projects alike in name by id, no project last"
        );
    }
}

#[test]
fn a_named_workspace_takes_a_heading_and_no_workspace_only_beside_one() {
    let ours = Some(("w", "Ours"));
    let alone = fleet(vec![placed(alfonso("a", "a"), ours, None)]);
    assert_eq!(rail(&alone, Sort::Asks), ["# Ours", "a"]);
    let mixed = fleet(vec![
        placed(alfonso("a", "a"), ours, None),
        alfonso("b", "b"),
    ]);
    assert_eq!(
        rail(&mixed, Sort::Name),
        ["# Ours", "a", "# No workspace", "b"]
    );
    let chosen = RailList {
        sort: Sort::Name,
        choices: vec![Choice::Workspace("w".into())],
    };
    assert_eq!(
        drawn(&lay_out(&mixed, &chosen, &[])),
        ["# Ours", "a"],
        "a workspace chosen alone keeps its heading"
    );
    let unplaced = fleet(vec![alfonso("a", "a"), alfonso("b", "b")]);
    assert_eq!(
        rail(&unplaced, Sort::Project),
        ["a", "b"],
        "no heading when every Fonso has no workspace"
    );
}

#[test]
fn project_headings_take_lone_members_but_never_repeat_their_workspace() {
    let ours = Some(("w", "Studio"));
    let model = fleet(vec![
        placed(alfonso("a", "a"), ours, Some(("p1", "studio"))),
        placed(alfonso("b", "b"), ours, Some(("p2", "billing"))),
        placed(alfonso("h", "h"), ours, None),
    ]);
    assert_eq!(
        rail(&model, Sort::Project),
        ["# Studio", "## billing", "b", "-", "a", "-", "h"],
        "a project of one takes a heading; one named like its workspace a gap"
    );
    assert_eq!(
        rail(&model, Sort::Asks),
        ["# Studio", "a", "b", "h"],
        "Most asks has no project headings"
    );
}

/// One project in a workspace: Zed leads it under the workspace head Hal,
/// Amy and Bob report to Zed and Dan to Amy; Cal reports to no one.
fn led() -> Model {
    let ours = Some(("w", "Ours"));
    let project = Some(("p", "proj"));
    fleet(vec![
        hired(placed(alfonso("dan", "Dan"), ours, project), "amy"),
        hired(placed(alfonso("bob", "Bob"), ours, project), "zed"),
        placed(alfonso("cal", "Cal"), ours, project),
        heads(placed(alfonso("zed", "Zed"), ours, project), "hal", "Hal"),
        hired(placed(alfonso("amy", "Amy"), ours, project), "zed"),
        placed(alfonso("hal", "Hal"), ours, None),
    ])
}

#[test]
fn most_asks_ranks_heads_by_their_own_badges_and_keeps_each_team_together() {
    let mut model = fleet(vec![
        pending(alfonso("mae", "Mae"), 3),
        pending(alfonso("clio", "Clio"), 2),
        pending(hired(alfonso("celia", "Celia"), "ada"), 1),
        pending(alfonso("ada", "Ada"), 3),
        pending(alfonso("colin", "Colin"), 2),
    ]);
    assert_eq!(
        rail(&model, Sort::Asks),
        ["ada", "  celia", "mae", "clio", "colin"]
    );
    // Neither summing a team's badges nor taking its largest badge gives
    // the head's own rank. The busiest report stays with its head.
    model.agents[0].pending = Some(4);
    model.agents[2].pending = Some(9);
    model
        .agents
        .push(pending(hired(alfonso("a", "A"), "ada"), 3));
    model
        .agents
        .push(pending(hired(alfonso("b", "B"), "celia"), 10));
    let drawn_order = ["mae", "ada", "  celia", "    b", "  a", "clio", "colin"];
    assert_eq!(rail(&model, Sort::Asks), drawn_order);
    model.agents.reverse();
    assert_eq!(rail(&model, Sort::Asks), drawn_order);
    assert_eq!(
        ids(&order(&model, &RailList::default())),
        ["mae", "ada", "celia", "b", "a", "clio", "colin"]
    );
}

#[test]
fn most_asks_nests_across_projects_but_never_restores_a_filtered_head() {
    let model = led();
    assert_eq!(
        rail(&model, Sort::Asks),
        [
            "# Ours", "cal", "hal", "  zed", "    amy", "dan ^Amy", "    bob"
        ]
    );
    let list = RailList {
        sort: Sort::Asks,
        choices: vec![Choice::Project("p".into())],
    };
    assert_eq!(
        drawn(&lay_out(&model, &list, &[])),
        ["# Ours", "cal", "zed ^Hal", "  amy", "    dan", "  bob"]
    );
}

#[test]
fn in_project_order_each_lead_comes_before_its_reports() {
    let model = led();
    assert_eq!(
        rail(&model, Sort::Project),
        [
            "# Ours", "## proj", "cal", "zed ^Hal", "  amy", "    dan", "  bob", "-", "hal"
        ],
        "a supervisor in another group is named, not nested under"
    );
    let rail = lay_out(&model, &sorted(Sort::Project), &[]);
    let nest = |id: &str| {
        rail.stops
            .iter()
            .find(|(agent, _)| agent.id == id)
            .map(|(_, nest)| nest.clone())
            .unwrap()
    };
    assert_eq!(
        nest("amy"),
        Nest {
            lines: vec![true],
            reports_to: Some("Zed")
        },
        "the line runs on to Bob"
    );
    assert_eq!(nest("dan").lines, [true, false]);
    assert_eq!(nest("bob").lines, [false]);
    assert_eq!(
        ids(&order(&model, &sorted(Sort::Project))),
        ["cal", "zed", "amy", "dan", "bob", "hal"],
        "the keys follow the rows"
    );
}

#[test]
fn name_order_never_nests_reports_but_names_their_supervisors() {
    let model = led();
    assert_eq!(
        rail(&model, Sort::Name),
        [
            "# Ours", "amy ^Zed", "bob ^Zed", "cal", "dan ^Amy", "hal", "zed ^Hal"
        ]
    );
    let rail = lay_out(&model, &sorted(Sort::Name), &[]);
    for (agent, nest) in &rail.stops {
        assert_eq!(
            nest.reports_to,
            model.supervisor_name(agent),
            "{}",
            agent.id
        );
        assert!(nest.lines.is_empty());
    }
    // Supervisors the fleet doesn't list: a workspace head is named by its
    // link; a project supervisor the fleet doesn't list, and a link with a
    // blank name, leave the row unnamed.
    let mut agents = led().agents;
    agents.push(heads(alfonso("o", "o"), "ocean", "Ocean head"));
    agents.push(hired(alfonso("g", "g"), "gone"));
    agents.push(heads(alfonso("k", "k"), "blank", " "));
    let model = fleet(agents);
    let rail = lay_out(&model, &sorted(Sort::Project), &[]);
    assert_eq!(rail.stops.len(), 9);
    for (agent, nest) in &rail.stops {
        assert_eq!(
            nest.reports_to,
            model.supervisor_name(agent),
            "{}",
            agent.id
        );
    }
    let named: Vec<Option<&str>> = ["o", "g", "k"]
        .iter()
        .map(|id| model.supervisor_name(model.agent(id).unwrap()))
        .collect();
    assert_eq!(named, [Some("Ocean head"), None, None]);
}

#[test]
fn only_the_members_of_a_loop_of_reports_stand_at_the_top() {
    let ours = Some(("w", "Ours"));
    let project = Some(("p", "proj"));
    let model = fleet(vec![
        hired(placed(alfonso("x", "X"), ours, project), "y"),
        hired(placed(alfonso("y", "Y"), ours, project), "x"),
        hired(placed(alfonso("w", "W"), ours, project), "x"),
        hired(placed(alfonso("s", "S"), ours, project), "s"),
        // A loop of three, and one hired under its first.
        hired(placed(alfonso("a", "A"), ours, project), "c"),
        hired(placed(alfonso("b", "B"), ours, project), "a"),
        hired(placed(alfonso("c", "C"), ours, project), "b"),
        hired(placed(alfonso("d", "D"), ours, project), "a"),
    ]);
    assert_eq!(
        rail(&model, Sort::Project),
        [
            "# Ours", "## proj", "a ^C", "  d", "b ^A", "c ^B", "s", "x ^Y", "  w", "y ^X"
        ],
        "a report of one in a loop still follows it; itself is no one"
    );
}

#[test]
fn a_report_too_deep_to_nest_still_follows_its_supervisor_and_names_it() {
    let ours = Some(("w", "Ours"));
    let project = Some(("p", "proj"));
    let model = fleet(vec![
        hired(placed(alfonso("a", "A"), ours, project), "x"),
        hired(placed(alfonso("b", "B"), ours, project), "a"),
        hired(placed(alfonso("x", "X"), ours, project), "y"),
        hired(placed(alfonso("xb", "Xb"), ours, project), "y"),
        hired(placed(alfonso("y", "Y"), ours, project), "z"),
        placed(alfonso("z", "Z"), ours, project),
    ]);
    assert_eq!(
        rail(&model, Sort::Project),
        [
            "# Ours", "## proj", "z", "  y", "    x", "a ^X", "  b", "    xb"
        ],
        "A starts again at the left edge right after X, not first by name"
    );
    let rail = lay_out(&model, &sorted(Sort::Project), &[]);
    let lines: Vec<(&str, Vec<bool>)> = rail
        .stops
        .iter()
        .map(|(agent, nest)| (agent.id.as_str(), nest.lines.clone()))
        .collect();
    assert_eq!(
        lines,
        [
            ("z", vec![]),
            ("y", vec![false]),
            ("x", vec![false, true]),
            ("a", vec![]),
            ("b", vec![false]),
            ("xb", vec![false, false]),
        ]
    );
    let (agent, nest) = &rail.stops[3];
    assert_eq!(agent.id, "a");
    assert_eq!(
        nest.elsewhere(),
        Some("X"),
        "its key's spoken words name its supervisor"
    );
}

#[test]
fn archived_filtered_out_and_other_shown_alfonsos_take_no_key() {
    let ours = Some(("w", "Ours"));
    let theirs = Some(("v", "Theirs"));
    let model = fleet(vec![
        placed(alfonso("a", "a"), ours, None),
        archived(placed(alfonso("old", "old"), ours, None)),
        placed(alfonso("b", "b"), theirs, None),
        heads(placed(alfonso("c", "c"), theirs, None), "b", "b"),
        archived(placed(alfonso("gone", "gone"), theirs, None)),
    ]);
    let ours_only = RailList {
        sort: Sort::Asks,
        choices: vec![Choice::Workspace("w".into())],
    };
    let rail = lay_out(&model, &ours_only, &["c", "old", "gone", "b", "c", "a"]);
    assert_eq!(drawn(&rail), ["# Ours", "a", "# also", "b", "c ^b"]);
    assert_eq!(ids(&order(&model, &ours_only)), ["a"]);
    assert_eq!(rail.stops.len(), 1);
}

#[test]
fn a_choice_no_row_carries_lists_no_one() {
    let model = fleet(vec![
        placed(alfonso("a", "a"), Some(("w", "Ours")), Some(("p", "proj"))),
        alfonso("b", "b"),
    ]);
    for stale in [
        Choice::Workspace("gone".into()),
        Choice::Project("gone".into()),
        Choice::NoProject(Some("gone".into())),
        // A name is not an id.
        Choice::Workspace("Ours".into()),
    ] {
        let list = RailList {
            sort: Sort::Project,
            choices: vec![stale.clone()],
        };
        let rail = lay_out(&model, &list, &["a"]);
        assert!(rail.stops.is_empty(), "{stale:?} matches no one");
        assert_eq!(
            drawn(&rail),
            ["# also", "a"],
            "the view's others don't hide that nothing matches"
        );
    }
    assert_eq!(lay_out(&model, &RailList::default(), &[]).stops.len(), 2);
}
