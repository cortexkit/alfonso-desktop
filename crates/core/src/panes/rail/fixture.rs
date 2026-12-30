//! Fleets for the rail's tests, built from plain facts.

use crate::model::{Agent, AgentState, Ask, AskKind, KeptForLater, Model, Place, Workspace};
use crate::wire::reporting::ReportLink;

use super::{Heading, Rail, Row};

/// An Alfonso called `name`, idle, with nothing waiting and no placement.
pub(super) fn alfonso(id: &str, name: &str) -> Agent {
    Agent {
        id: id.into(),
        name: name.into(),
        tint: String::new(),
        ground: None,
        project: String::new(),
        harness: String::new(),
        project_id: None,
        reference_project: None,
        workspace: None,
        reporting: Default::default(),
        project_supervisor: None,
        status: String::new(),
        accent: String::new(),
        model: String::new(),
        mc: false,
        state: AgentState::Idle,
        paused: None,
        since: 0,
        pending: None,
        creature: None,
        lanes: None,
        running: None,
        unreadable: Vec::new(),
        dnd: Vec::new(),
        place: None,
        plan: None,
    }
}

/// `agent` placed in a workspace and a project, each given as id and name.
pub(super) fn placed(
    mut agent: Agent,
    workspace: Option<(&str, &str)>,
    project: Option<(&str, &str)>,
) -> Agent {
    agent.workspace = workspace.map(|(id, name)| Workspace {
        id: id.into(),
        name: name.into(),
    });
    agent.project_id = project.map(|(id, _)| id.to_owned());
    agent.project = project.map_or_else(String::new, |(_, name)| name.to_owned());
    agent
}

/// `agent` hired in its project under the Alfonso `supervisor`.
pub(super) fn hired(mut agent: Agent, supervisor: &str) -> Agent {
    agent.project_supervisor = Some(supervisor.into());
    agent
}

/// `agent` reporting to the workspace head `head`, called `name`.
pub(super) fn heads(mut agent: Agent, head: &str, name: &str) -> Agent {
    agent.reporting.reports_to = Some(ReportLink {
        agent_id: head.into(),
        name: name.into(),
    });
    agent
}

/// `agent` with Prefrontal's count of its asks.
pub(super) fn pending(mut agent: Agent, count: u64) -> Agent {
    agent.pending = Some(count);
    agent
}

/// `agent`, archived.
pub(super) fn archived(mut agent: Agent) -> Agent {
    agent.place = Some(Place {
        agent_id: agent.id.clone(),
        status: "archived".into(),
        holder_name: None,
        holder_box: None,
        archive_id: Some("archive".into()),
        archived_on: None,
        archived_on_name: None,
        stale: false,
        moving: None,
    });
    agent
}

pub(super) fn fleet(agents: Vec<Agent>) -> Model {
    Model::live(0, agents, Default::default())
}

/// An open ask or approval of `agent`, or one kept for later.
pub(super) fn ask(id: &str, agent: &str, kind: AskKind, kept: bool) -> Ask {
    let mut ask = Model::sample(0).asks.swap_remove(0);
    ask.id = id.into();
    ask.agent = agent.into();
    ask.kind = kind;
    ask.kept = kept.then_some(KeptForLater {
        note: None,
        at: None,
    });
    ask
}

pub(super) fn ids<'a>(agents: &[&'a Agent]) -> Vec<&'a str> {
    agents.iter().map(|agent| agent.id.as_str()).collect()
}

/// The rail's rows as short words: `# name` for a workspace's heading,
/// `## name` for a project's, `# also` for the view's others, `-` for a
/// gap, and an Alfonso's id indented two spaces a level, with the name of
/// the Alfonso it reports to after a `^` when the row names it.
pub(super) fn drawn(rail: &Rail) -> Vec<String> {
    rail.rows
        .iter()
        .map(|row| match row {
            Row::Heading(Heading::Workspace(name)) => format!("# {name}"),
            Row::Heading(Heading::Project(name)) => format!("## {name}"),
            Row::Heading(Heading::Outside) => "# also".to_owned(),
            Row::Gap => "-".to_owned(),
            Row::Alfonso(agent, nest) => {
                let named = nest
                    .elsewhere()
                    .map_or_else(String::new, |name| format!(" ^{name}"));
                format!("{}{}{named}", "  ".repeat(nest.depth()), agent.id)
            }
        })
        .collect()
}
