//! Pictures of a workspace's heads on its page, and the sample tree of heads
//! the details and hire pictures and window tests share: Entorhinal's
//! identity for each head, and Prefrontal's fleet row naming the head it
//! reports to, shaped as Prefrontal's `hire-app-v1` fleet sample carries it.
//! Nothing here sends.

use alfonso_core::wire::agent_details::{Persona, PersonaSource};
use alfonso_core::wire::decode;
use alfonso_core::wire::reporting::ReportLink;
use alfonso_core::wire::residence::{Residence, Workspace};
use cortexkit_agent_identity::{AgentFleetIdentityReply, Presence};
use serde_json::json;

use crate::Scene;
use crate::state::App;

/// One head of a sample tree.
pub(crate) struct SampleHead {
    /// The sample Alfonso it is, whose avatar it shows.
    pub(crate) id: String,
    pub(crate) name: String,
    /// The project it heads, by id and name; none for a workspace head.
    pub(crate) project: Option<(&'static str, &'static str)>,
    /// The head it reports to, by id; none reports to the person.
    pub(crate) under: Option<String>,
}

impl SampleHead {
    pub(crate) fn workspace(id: &str, name: &str, under: Option<&str>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            project: None,
            under: under.map(str::to_owned),
        }
    }

    pub(crate) fn project(
        id: &str,
        name: &str,
        project: (&'static str, &'static str),
        under: &str,
    ) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            project: Some(project),
            under: Some(under.into()),
        }
    }
}

/// Puts `heads` into the fleet of the workspace `workspace` (its id and
/// name), in place of what the fleet held for the same Alfonsos: each one's
/// identity, with its seat, and its fleet row naming the head above it.
pub(crate) fn place_heads(s: &mut App, workspace: (&str, &str), heads: &[SampleHead]) {
    let rows: Vec<_> = heads
        .iter()
        .map(|head| {
            let role = if head.project.is_some() {
                "head"
            } else {
                "workspace_head"
            };
            let mut row = json!({
                "agentId": head.id, "displayName": head.name, "tag": "", "labels": [],
                "role": role, "workspace": {"id": workspace.0, "name": workspace.1},
            });
            if let Some((id, name)) = head.project {
                row["project"] = json!({"id": id, "name": name, "canonicalRoot": "~/Work"});
            }
            row
        })
        .collect();
    let body = json!({"result": {"agents": rows, "generation": 1, "incarnation": "fixture",
        "logPosition": 0, "token": "fixture:1", "unchanged": false}});
    let reply: AgentFleetIdentityReply =
        decode(&serde_json::to_vec(&body).unwrap()).expect("sample identities");
    let Presence::Present(placed) = reply.agents else {
        unreachable!("the sample identities are complete")
    };
    let mut agents: Vec<_> = std::mem::take(&mut s.data.fleet.agents)
        .into_values()
        .filter(|agent| !heads.iter().any(|head| head.id == agent.agent_id))
        .collect();
    agents.extend(placed);
    s.data.fleet.replace(agents);

    let sample = crate::dialog::hire::scenes::sample("fleet-hired-agents");
    let name_of = |id: &str| {
        heads
            .iter()
            .find(|head| head.id == id)
            .map_or_else(|| id.to_owned(), |head| head.name.clone())
    };
    for head in heads {
        let row = s
            .data
            .residences
            .rows
            .entry(head.id.clone())
            .or_insert_with(|| {
                // The sampled rows of a project head and of a workspace head.
                let at = if head.project.is_some() { 0 } else { 1 };
                let mut row = sample["reply"]["result"]["agents"][at].clone();
                row["agentId"] = json!(head.id);
                serde_json::from_value::<Residence>(row).expect("the sampled fleet row")
            });
        row.reporting.reports_to = head.under.as_deref().map(|id| ReportLink {
            agent_id: id.into(),
            name: name_of(id),
        });
        if head.project.is_none() {
            row.seat = Some("workspace_head".into());
            row.workspace = Some(Workspace {
                id: workspace.0.into(),
                name: Some(workspace.1.into()),
            });
        }
    }
}

/// Gives `id` the persona its details would name.
pub(crate) fn persona(s: &mut App, id: &str, title: &str, source: PersonaSource) {
    s.data
        .details
        .by_agent
        .entry(id.into())
        .or_default()
        .persona = Some(Persona {
        id: title.to_lowercase(),
        title: title.into(),
        source,
    });
}

/// The heads of the Bakehouse workspace as the page's picture shows them:
/// Juno and Leo report to the person; Ada and Mira to Juno; the heads of
/// bakery-orders and phrasebook to Ada.
pub(crate) fn tree(long: bool) -> Vec<SampleHead> {
    let named = |name: &str| {
        if long {
            format!("{name}WithAVeryLongName")
                .chars()
                .take(24)
                .collect()
        } else {
            name.to_owned()
        }
    };
    vec![
        SampleHead::workspace("Theodore", &named("Juno"), None),
        SampleHead::workspace("Colin", &named("Ada"), Some("Theodore")),
        SampleHead::project("Clio", "Clio", ("desktop", "bakery-orders"), "Colin"),
        SampleHead::project("Mae", "Mae", ("mc", "phrasebook"), "Colin"),
        SampleHead::workspace("Conrad", &named("Mira"), Some("Theodore")),
        SampleHead::workspace("Alma", &named("Leo"), None),
    ]
}

/// The workspace's page with its heads, each workspace head's persona read.
pub(super) fn heads(s: &mut App, long: bool) {
    super::scene(s, "workspace");
    place_heads(s, ("ck", "Bakehouse"), &tree(long));
    let lead = if long {
        "An engineering lead for every project in the workspace"
    } else {
        "Engineering lead"
    };
    persona(s, "Theodore", "Alfonso", PersonaSource::Builtin);
    persona(
        s,
        "Colin",
        lead,
        PersonaSource::Catalog {
            package: "@cortexkit/engineering-lead".into(),
            version: "1.2.0".into(),
        },
    );
    persona(s, "Conrad", "Marketing lead", PersonaSource::Unknown);
    persona(s, "Alma", "Alfonso", PersonaSource::Builtin);
}

/// Registered in `scene_table.rs`.
pub(crate) const HEADS_SCENES: &[Scene] = &[
    ("projects-heads", |s| heads(s, false)),
    ("projects-heads-long", |s| heads(s, true)),
];
