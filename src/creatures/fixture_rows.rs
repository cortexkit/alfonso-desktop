use alfonso_core::{
    model::{AgentState, Model, Source},
    wire::avatars::{Genomes, StoredGenome},
};
use serde::Deserialize;

const GENOME_A: &str = include_str!("../../fixtures/avatar-image-v1/wild-port-0005.hex");
pub(super) const GENOME_B: &str = include_str!("../../fixtures/avatar-image-v1/wild-port-0022.hex");

#[derive(Deserialize)]
pub(super) struct Entry {
    #[serde(rename = "type")]
    pub(super) avatar_type: String,
    pub(super) genome: String,
    pub(super) version: u32,
    #[cfg(test)]
    pub(super) file: String,
    #[cfg(test)]
    pub(super) mood: String,
    #[cfg(test)]
    pub(super) size_px: u32,
    #[cfg(test)]
    pub(super) ground_shadow: String,
    #[cfg(test)]
    pub(super) alpha: String,
}

impl Entry {
    pub(super) fn stored(&self) -> StoredGenome {
        let genome = match self.genome.as_str() {
            "wild-port-0005" => GENOME_A,
            "wild-port-0022" => GENOME_B,
            name => panic!("the pinned manifest names an unbundled genome: {name}"),
        };
        stored(genome, &self.avatar_type, self.version)
    }
}

pub(super) fn entries() -> Vec<Entry> {
    #[derive(Deserialize)]
    struct Manifest {
        entries: Vec<Entry>,
    }
    serde_json::from_str::<Manifest>(include_str!("../../fixtures/avatar-image-v1/manifest.json"))
        .expect("the pinned avatar image manifest")
        .entries
}

pub(super) fn stored(genome: &str, avatar_type: &str, version: u32) -> StoredGenome {
    StoredGenome {
        agent_id: String::new(),
        genome: genome.into(),
        avatar_type: avatar_type.into(),
        version: Some(version),
    }
}

/// Gives sample agents real rows without starting any live source.
pub(super) fn fleet(rows: Vec<StoredGenome>) -> (Model, Genomes) {
    with_genomes(Model::sample(0), rows)
}

fn with_genomes(mut model: Model, rows: Vec<StoredGenome>) -> (Model, Genomes) {
    model.source = Source::Live;
    assert!(model.agents.len() >= rows.len());
    model.agents.truncate(rows.len());
    model.asks.clear();
    model.boards.clear();
    let mut genomes = Genomes::default();
    for (index, (agent, mut row)) in model.agents.iter_mut().zip(rows).enumerate() {
        agent.state = AgentState::Idle;
        agent.since = 0;
        agent.pending = Some(0);
        let fingerprint = format!("{index:08x}");
        agent.creature = Some(fingerprint.clone());
        row.agent_id.clone_from(&agent.id);
        genomes
            .by_agent
            .insert(agent.id.clone(), (fingerprint, row));
    }
    (model, genomes)
}

#[cfg(test)]
pub(super) fn wild_fleet() -> (Model, Genomes) {
    let mut model = Model::sample(0);
    let original = model.agents.len();
    // Measure exactly 43 agents even if the sample fleet changes.
    for index in original..43 {
        let mut agent = model.agents[(index - original) % original].clone();
        agent.id = format!("avatar-timing-{index}");
        agent.name = format!("Fonso {index}");
        model.agents.push(agent);
    }
    with_genomes(
        model,
        (0..43)
            .map(|i| stored([GENOME_A, GENOME_B][i % 2], avatar::WILD, 2))
            .collect(),
    )
}
